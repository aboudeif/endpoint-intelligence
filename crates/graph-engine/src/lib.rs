//! Graph model: entities + temporal relationships (plan §8), topology
//! reconstruction at a past timestamp (§8.4, §15.2), and building the
//! process/connection topology the UI renders.
//!
//! The graph is a derived view: SQLite remains the source of truth (§9.1),
//! and every relationship carries confidence + attribution method so
//! inferred edges are never rendered as observed facts (§2.4).

use ei_common::{
    attribution_methods, entity_kinds, relationship_kinds, Attribution, ConnectionRecord, Entity,
    ProcessInstance, Relationship, CONFIDENCE_EXACT, CONFIDENCE_INFERRED,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphModel {
    pub entities: BTreeMap<String, Entity>,
    pub relationships: Vec<Relationship>,
}

impl GraphModel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces an entity (same id = same node, refreshed data).
    pub fn add_entity(&mut self, entity: Entity) {
        self.entities.insert(entity.id.clone(), entity);
    }

    /// Inserts a relationship, replacing any existing one with the same id
    /// (incremental updates, plan §20 Workstream J).
    pub fn add_relationship(&mut self, relationship: Relationship) {
        if let Some(existing) = self
            .relationships
            .iter_mut()
            .find(|r| r.id == relationship.id)
        {
            *existing = relationship;
        } else {
            self.relationships.push(relationship);
        }
    }

    pub fn entity(&self, id: &str) -> Option<&Entity> {
        self.entities.get(id)
    }

    pub fn relationships_for(&self, id: &str) -> Vec<&Relationship> {
        self.relationships
            .iter()
            .filter(|r| r.from == id || r.to == id)
            .collect()
    }

    pub fn outgoing(&self, id: &str) -> Vec<&Entity> {
        self.relationships
            .iter()
            .filter(|r| r.from == id)
            .filter_map(|r| self.entities.get(&r.to))
            .collect()
    }

    pub fn incoming(&self, id: &str) -> Vec<&Entity> {
        self.relationships
            .iter()
            .filter(|r| r.to == id)
            .filter_map(|r| self.entities.get(&r.from))
            .collect()
    }

    /// Adjacent entities in either direction, de-duplicated, id-ordered.
    pub fn neighbors(&self, id: &str) -> Vec<&Entity> {
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for rel in &self.relationships {
            let other = if rel.from == id {
                Some(rel.to.as_str())
            } else if rel.to == id {
                Some(rel.from.as_str())
            } else {
                None
            };
            if let Some(other) = other {
                if seen.insert(other.to_string()) {
                    if let Some(entity) = self.entities.get(other) {
                        out.push(entity);
                    }
                }
            }
        }
        out
    }

    /// Reconstructs the topology as it was at `timestamp_ms` (§8.4):
    /// relationships outside their validity window are dropped, and process
    /// entities whose recorded lifetime (attributes `started_at`/`exited_at`)
    /// excludes the timestamp are dropped with their edges.
    pub fn topology_at(&self, timestamp_ms: i64) -> GraphModel {
        let mut out = GraphModel::new();
        for entity in self.entities.values() {
            if entity_alive_at(entity, timestamp_ms) {
                out.add_entity(entity.clone());
            }
        }
        for rel in &self.relationships {
            if rel.is_valid_at(timestamp_ms)
                && out.entities.contains_key(&rel.from)
                && out.entities.contains_key(&rel.to)
            {
                out.add_relationship(rel.clone());
            }
        }
        out
    }

    /// Wire shape consumed by the frontend topology query:
    /// `{ "entities": [...], "relationships": [...] }` (see
    /// contracts/json-schema/query-payloads.md).
    pub fn to_json(&self) -> Value {
        json!({
            "entities": self.entities.values().collect::<Vec<_>>(),
            "relationships": self.relationships,
        })
    }
}

fn entity_alive_at(entity: &Entity, timestamp_ms: i64) -> bool {
    if entity.kind != entity_kinds::PROCESS_INSTANCE {
        return true;
    }
    let started = entity.attributes.get("started_at").and_then(Value::as_i64);
    let exited = entity.attributes.get("exited_at").and_then(Value::as_i64);
    started.is_none_or(|s| timestamp_ms >= s) && exited.is_none_or(|e| timestamp_ms <= e)
}

fn process_entity(process: &ProcessInstance) -> Entity {
    // Summary attributes only: the topology payload also carries the full
    // ProcessInstance records in `processes`. Embedding the full record in
    // every entity duplicated the largest part of the response and helped
    // push a real machine's topology over the alpha.3 frame cap.
    Entity::new(
        process.instance_id.clone(),
        entity_kinds::PROCESS_INSTANCE,
        process.name.clone(),
    )
    .with_attributes(json!({
        "instance_id": process.instance_id,
        "pid": process.pid,
        "parent_instance_id": process.parent_instance_id,
        "name": process.name,
        "status": process.status,
        "started_at": process.started_at,
        "exited_at": process.exited_at,
        "cpu_percent": process.cpu_percent,
        "memory_bytes": process.memory_bytes,
    }))
}

fn endpoint_id(addr: &str, port: u16) -> String {
    format!("endpoint:{addr}:{port}")
}

/// Builds the process topology: process nodes, PARENT_OF edges, connection
/// nodes, and CONNECTS_TO edges process -> connection -> remote endpoint.
/// A connection without a process instance is linked by PID only when
/// exactly one supplied process matches, and then as *inferred* (§6.7);
/// ambiguous/unattributed connections stay unlinked rather than guessed.
pub fn build_process_topology(
    processes: &[ProcessInstance],
    connections: &[ConnectionRecord],
) -> GraphModel {
    let mut graph = GraphModel::new();
    let known: std::collections::HashSet<&str> =
        processes.iter().map(|p| p.instance_id.as_str()).collect();

    for process in processes {
        graph.add_entity(process_entity(process));
    }
    for process in processes {
        if let Some(parent) = &process.parent_instance_id {
            if known.contains(parent.as_str()) {
                let mut rel = Relationship::new(
                    parent.clone(),
                    process.instance_id.clone(),
                    relationship_kinds::PARENT_OF,
                );
                rel.id = format!("rel:parent_of:{parent}->{}", process.instance_id);
                rel.valid_from = Some(process.started_at);
                rel.valid_to = process.exited_at;
                rel.observed_at = process.started_at;
                graph.add_relationship(rel);
            }
        }
    }

    for connection in connections {
        let label = match (&connection.remote_addr, connection.remote_port) {
            (Some(addr), Some(port)) => format!("{} {addr}:{port}", connection.protocol),
            _ => format!(
                "{} {}:{}",
                connection.protocol, connection.local_addr, connection.local_port
            ),
        };
        graph.add_entity(
            Entity::new(connection.id.clone(), entity_kinds::CONNECTION, label).with_attributes(
                // Summary only; full ConnectionRecord is in `connections`.
                json!({
                    "id": connection.id,
                    "process_instance_id": connection.process_instance_id,
                    "pid": connection.pid,
                    "protocol": connection.protocol,
                    "state": connection.state,
                    "attribution": connection.attribution,
                    "first_seen": connection.first_seen,
                    "last_seen": connection.last_seen,
                }),
            ),
        );

        // Process -> connection edge, with honest attribution.
        let (owner, confidence, method) = match &connection.process_instance_id {
            Some(id) if known.contains(id.as_str()) => (
                Some(id.clone()),
                if connection.attribution == Attribution::Exact {
                    CONFIDENCE_EXACT
                } else {
                    CONFIDENCE_INFERRED
                },
                attribution_methods::OBSERVED,
            ),
            _ => match connection.pid {
                Some(pid) => {
                    let candidates: Vec<&ProcessInstance> = processes
                        .iter()
                        .filter(|p| p.pid == pid && p.was_alive_at(connection.first_seen))
                        .collect();
                    if candidates.len() == 1 {
                        (
                            Some(candidates[0].instance_id.clone()),
                            CONFIDENCE_INFERRED,
                            attribution_methods::PID_TIME_OVERLAP,
                        )
                    } else {
                        (None, 0.0, attribution_methods::UNKNOWN)
                    }
                }
                None => (None, 0.0, attribution_methods::UNKNOWN),
            },
        };
        if let Some(owner) = owner {
            let mut rel = Relationship::new(
                owner.clone(),
                connection.id.clone(),
                relationship_kinds::CONNECTS_TO,
            );
            rel.id = format!("rel:connects_to:{owner}->{}", connection.id);
            rel.valid_from = Some(connection.first_seen);
            rel.valid_to = Some(connection.last_seen);
            rel.observed_at = connection.last_seen;
            rel.confidence = confidence;
            rel.attribution_method = method.to_string();
            graph.add_relationship(rel);
        }

        // Connection -> remote endpoint edge.
        if let (Some(addr), Some(port)) = (&connection.remote_addr, connection.remote_port) {
            let id = endpoint_id(addr, port);
            graph.add_entity(
                Entity::new(
                    id.clone(),
                    entity_kinds::NETWORK_ENDPOINT,
                    format!("{addr}:{port}"),
                )
                .with_attributes(json!({ "address": addr, "port": port })),
            );
            let mut rel = Relationship::new(
                connection.id.clone(),
                id.clone(),
                relationship_kinds::CONNECTS_TO,
            );
            rel.id = format!("rel:connects_to:{}->{id}", connection.id);
            rel.valid_from = Some(connection.first_seen);
            rel.valid_to = Some(connection.last_seen);
            rel.observed_at = connection.last_seen;
            graph.add_relationship(rel);
        }
    }
    graph
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: &str, pid: u32, parent: Option<&str>, started: i64) -> ProcessInstance {
        let mut p = ProcessInstance::new(id, pid, format!("{id}.exe"), started);
        p.parent_instance_id = parent.map(str::to_string);
        p
    }

    #[test]
    fn topology_links_parents_connections_endpoints() {
        let parent = process("proc-1", 10, None, 100);
        let child = process("proc-2", 11, Some("proc-1"), 200);
        let mut conn = ConnectionRecord::new("conn-1", "tcp", "10.0.0.2", 51000);
        conn.process_instance_id = Some("proc-2".into());
        conn.pid = Some(11);
        conn.remote_addr = Some("93.184.216.34".into());
        conn.remote_port = Some(443);
        conn.first_seen = 300;
        conn.last_seen = 400;
        conn.attribution = Attribution::Exact;

        let graph = build_process_topology(&[parent, child], &[conn]);
        assert_eq!(graph.entities.len(), 4); // 2 processes + connection + endpoint
        let child_neighbors: Vec<&str> = graph
            .neighbors("proc-2")
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert!(child_neighbors.contains(&"proc-1"));
        assert!(child_neighbors.contains(&"conn-1"));
        let json = graph.to_json();
        assert_eq!(json["entities"].as_array().unwrap().len(), 4);
        assert_eq!(json["relationships"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn pid_only_connection_is_inferred_and_ambiguous_stays_unlinked() {
        let a = process("proc-1", 10, None, 100);
        let mut b = process("proc-2", 10, None, 100); // same pid, overlapping
        b.started_at = 150;
        let mut conn = ConnectionRecord::new("conn-1", "tcp", "10.0.0.2", 51000);
        conn.pid = Some(10);
        conn.first_seen = 200;
        conn.last_seen = 250;
        let graph = build_process_topology(&[a.clone(), b], &[conn.clone()]);
        assert!(graph.relationships_for("conn-1").is_empty());

        let graph = build_process_topology(&[a], &[conn]);
        let rels = graph.relationships_for("conn-1");
        assert_eq!(rels.len(), 1);
        assert_eq!(
            rels[0].attribution_method,
            attribution_methods::PID_TIME_OVERLAP
        );
        assert!(rels[0].confidence < 1.0);
    }

    #[test]
    fn topology_at_reconstructs_the_past() {
        let parent = process("proc-1", 10, None, 100);
        let mut child = process("proc-2", 11, Some("proc-1"), 200);
        child.exited_at = Some(300);
        let graph = build_process_topology(&[parent, child], &[]);
        assert_eq!(graph.topology_at(150).entities.len(), 1); // child not born
        assert_eq!(graph.topology_at(250).entities.len(), 2);
        assert_eq!(graph.topology_at(250).relationships.len(), 1);
        assert_eq!(graph.topology_at(350).entities.len(), 1); // child exited
        assert!(graph.topology_at(350).relationships.is_empty());
    }

    #[test]
    fn add_relationship_replaces_by_id() {
        let mut graph = GraphModel::new();
        graph.add_entity(Entity::new("a", entity_kinds::HOST, "host"));
        graph.add_entity(Entity::new("b", entity_kinds::SERVICE, "svc"));
        let mut rel = Relationship::new("a", "b", relationship_kinds::DEPENDS_ON);
        rel.id = "r1".into();
        graph.add_relationship(rel.clone());
        rel.confidence = 0.5;
        graph.add_relationship(rel);
        assert_eq!(graph.relationships.len(), 1);
        assert_eq!(graph.relationships[0].confidence, 0.5);
    }
}
