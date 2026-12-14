//! Graph model: entities + temporal relationships (plan §8), topology
//! reconstruction at a past timestamp (§8.4, §15.2), and building the
//! process/connection topology the UI renders.
//!
//! The graph is a derived view: SQLite remains the source of truth (§9.1),
//! and every relationship carries confidence + attribution method so
//! inferred edges are never rendered as observed facts (§2.4).

pub mod neighborhood;
pub use neighborhood::GraphError;

use ei_common::{
    attribution_methods, entity_kinds, graph_ids, group_kinds, relationship_kinds, Attribution,
    ConnectionRecord, Entity, ProcessInstance, Relationship, CONFIDENCE_EXACT, CONFIDENCE_INFERRED,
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
        out.refresh_group_counts(true);
        out
    }

    /// Recomputes every group entity's `member_count` from its live
    /// `CONTAINS` edges. With `drop_empty_scoped`, entity-scoped groups
    /// with no members at this instant are removed with their edges;
    /// device groups stay so the root graph shape is stable.
    fn refresh_group_counts(&mut self, drop_empty_scoped: bool) {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for rel in &self.relationships {
            if rel.kind == relationship_kinds::CONTAINS
                && self.entities.contains_key(&rel.to)
                && self
                    .entities
                    .get(&rel.from)
                    .is_some_and(|e| e.kind == entity_kinds::GROUP)
            {
                *counts.entry(rel.from.clone()).or_default() += 1;
            }
        }
        let mut drop_ids: Vec<String> = Vec::new();
        for entity in self.entities.values_mut() {
            if entity.kind != entity_kinds::GROUP {
                continue;
            }
            let count = counts.get(&entity.id).copied().unwrap_or(0);
            if let Value::Object(map) = &mut entity.attributes {
                map.insert("member_count".into(), json!(count));
                let scoped = map.get("scope_entity_id").is_some_and(|v| !v.is_null());
                if drop_empty_scoped && scoped && count == 0 {
                    drop_ids.push(entity.id.clone());
                }
            }
        }
        if !drop_ids.is_empty() {
            self.entities.retain(|id, _| !drop_ids.contains(id));
            self.relationships
                .retain(|r| !drop_ids.contains(&r.from) && !drop_ids.contains(&r.to));
        }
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
    let attr = |key: &str| entity.attributes.get(key).and_then(Value::as_i64);
    match entity.kind.as_str() {
        entity_kinds::PROCESS_INSTANCE => {
            attr("started_at").is_none_or(|s| timestamp_ms >= s)
                && attr("exited_at").is_none_or(|e| timestamp_ms <= e)
        }
        // A connection existed only inside its observed window.
        entity_kinds::CONNECTION => {
            attr("first_seen").is_none_or(|s| timestamp_ms >= s)
                && attr("last_seen").is_none_or(|e| timestamp_ms <= e)
        }
        // A file is known from its first observed activity onward;
        // deletion is an activity, not proof of absence afterwards.
        entity_kinds::FILE => attr("first_observed_at_ms").is_none_or(|s| timestamp_ms >= s),
        // Service inventory and resource values are current snapshots:
        // presenting them at a past instant would fabricate history.
        entity_kinds::SERVICE | entity_kinds::DRIVER | entity_kinds::RESOURCE => {
            attr("observed_at_ms").is_none_or(|s| timestamp_ms >= s)
        }
        _ => true,
    }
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
        // Graph-first node cards show disk/network/thread values directly
        // on the process node (plan §5.1); numeric summaries only, the
        // full record still travels in topology `processes`.
        "disk_read_bps": process.disk_read_bps,
        "disk_write_bps": process.disk_write_bps,
        "net_rx_bps": process.net_rx_bps,
        "net_tx_bps": process.net_tx_bps,
        "thread_count": process.thread_count,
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
    build_base_topology(processes, connections).0
}

/// Base topology plus the resolved connection-owner map (connection id
/// -> process instance id) the endpoint graph needs for scoped network
/// groups. Ownership follows the same attribution rules as the edges.
fn build_base_topology(
    processes: &[ProcessInstance],
    connections: &[ConnectionRecord],
) -> (GraphModel, BTreeMap<String, String>) {
    let mut graph = GraphModel::new();
    let mut connection_owners: BTreeMap<String, String> = BTreeMap::new();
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
                    "status": connection.state,
                    "local_addr": connection.local_addr,
                    "local_port": connection.local_port,
                    "remote_addr": connection.remote_addr,
                    "remote_port": connection.remote_port,
                    "bytes_sent": connection.bytes_sent,
                    "bytes_received": connection.bytes_received,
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
            connection_owners.insert(connection.id.clone(), owner.clone());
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
            // Merge repeat sightings of one endpoint: protocols and the
            // connection count accumulate instead of last-write-wins.
            // No DNS hostname is invented from an address (plan §5.6).
            match graph.entities.get_mut(&id) {
                Some(existing) => {
                    if let Value::Object(map) = &mut existing.attributes {
                        let count = map
                            .get("connection_count")
                            .and_then(Value::as_u64)
                            .unwrap_or(0)
                            + 1;
                        map.insert("connection_count".into(), json!(count));
                        let protocols = map
                            .entry("protocols".to_string())
                            .or_insert_with(|| json!([]));
                        if let Value::Array(list) = protocols {
                            let proto = json!(connection.protocol);
                            if !list.contains(&proto) {
                                list.push(proto);
                            }
                        }
                    }
                }
                None => graph.add_entity(
                    Entity::new(
                        id.clone(),
                        entity_kinds::NETWORK_ENDPOINT,
                        format!("{addr}:{port}"),
                    )
                    .with_attributes(json!({
                        "address": addr,
                        "port": port,
                        "protocols": [connection.protocol],
                        "connection_count": 1,
                        "hostname": Value::Null,
                    })),
                ),
            }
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
    (graph, connection_owners)
}

/// One service/driver inventory row for graph construction (plan §9.3).
/// The agent maps SCM records into this shape; `pid` is the hosting
/// process id when the SCM reports one (0/absent = not running).
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceGraphInput {
    pub name: String,
    pub display_name: String,
    /// `service` or `driver` (entity_kinds values).
    pub entity_kind: String,
    pub state: String,
    pub start_type: String,
    pub pid: Option<u32>,
    pub binary_path: Option<String>,
    pub dependencies: Vec<String>,
}

/// One observed file activity for graph construction (plan §9.4).
/// `associated_process_instance_id` is only set by collectors with
/// reliable attribution; the notify watcher never sets it.
#[derive(Debug, Clone, PartialEq)]
pub struct FileGraphInput {
    pub path: String,
    /// created | modified | deleted | renamed | metadata_changed |
    /// inventoried (file-intelligence action vocabulary).
    pub action: String,
    pub size_bytes: Option<u64>,
    pub modified_at_ms: Option<i64>,
    pub observed_at_ms: i64,
    pub associated_process_instance_id: Option<String>,
    pub attribution: Attribution,
}

/// Everything `build_endpoint_graph` needs. Services/files carry
/// availability so an empty group can say "unavailable" instead of
/// implying "none exist" (plan §16.2 honest unavailable states).
#[derive(Debug, Clone, PartialEq)]
pub struct EndpointGraphInputs {
    pub host_id: String,
    pub processes: Vec<ProcessInstance>,
    pub connections: Vec<ConnectionRecord>,
    pub services: Vec<ServiceGraphInput>,
    pub services_available: bool,
    pub services_status_detail: String,
    pub files: Vec<FileGraphInput>,
    pub files_status_detail: String,
    pub generated_at_ms: i64,
}

#[derive(Clone)]
struct GroupMember {
    id: String,
    valid_from: Option<i64>,
    valid_to: Option<i64>,
    observed_at: i64,
}

/// Adds a derived group entity plus its `CONTAINS` member edges and
/// returns the group id (device-scoped when `scope_entity_id` is None).
fn add_group(
    graph: &mut GraphModel,
    label: &str,
    group_kind: &str,
    member_kind: &str,
    scope_entity_id: Option<&str>,
    members: Vec<GroupMember>,
    extra_attributes: Value,
) -> String {
    let group_id = match scope_entity_id {
        Some(scope) => graph_ids::scoped_group(group_kind, scope),
        None => graph_ids::device_group(group_kind),
    };
    let group_id = group_id.as_str();
    let mut attributes = json!({
        "group_kind": group_kind,
        "member_kind": member_kind,
        "member_count": members.len(),
        "scope_entity_id": scope_entity_id,
        "is_group": true,
    });
    if let (Value::Object(map), Value::Object(extra)) = (&mut attributes, extra_attributes) {
        map.extend(extra);
    }
    graph.add_entity(Entity::new(group_id, entity_kinds::GROUP, label).with_attributes(attributes));
    for member in members {
        let mut rel = Relationship::new(
            group_id.to_string(),
            member.id.clone(),
            relationship_kinds::CONTAINS,
        );
        rel.id = format!("rel:contains:{group_id}->{}", member.id);
        rel.valid_from = member.valid_from;
        rel.valid_to = member.valid_to;
        rel.observed_at = member.observed_at;
        rel.confidence = CONFIDENCE_EXACT;
        rel.attribution_method = attribution_methods::DERIVED_GROUPING.to_string();
        graph.add_relationship(rel);
    }
    group_id.to_string()
}

fn add_contains(graph: &mut GraphModel, from: &str, to: &str, observed_at: i64) {
    let mut rel = Relationship::new(
        from.to_string(),
        to.to_string(),
        relationship_kinds::CONTAINS,
    );
    rel.id = format!("rel:contains:{from}->{to}");
    rel.observed_at = observed_at;
    rel.confidence = CONFIDENCE_EXACT;
    rel.attribution_method = attribution_methods::DERIVED_GROUPING.to_string();
    graph.add_relationship(rel);
}

fn process_member(process: &ProcessInstance) -> GroupMember {
    GroupMember {
        id: process.instance_id.clone(),
        valid_from: Some(process.started_at),
        valid_to: process.exited_at,
        observed_at: process.started_at,
    }
}

fn connection_member(connection: &ConnectionRecord) -> GroupMember {
    GroupMember {
        id: connection.id.clone(),
        valid_from: Some(connection.first_seen),
        valid_to: Some(connection.last_seen),
        observed_at: connection.last_seen,
    }
}

/// Builds the full endpoint graph for `graph_neighborhood`: device root,
/// device groups (Processes/Network/Files/Services), process/connection/
/// endpoint base topology, scoped child/network/files groups, service
/// entities with PID-supported hosting edges, file entities (process
/// edges only with reliable attribution; otherwise the unattributed
/// device Files group), and correctly scoped resource nodes.
/// Thread/module entities are not built: no collector supplies real
/// thread/module identities yet, and counts alone must not be dressed
/// up as entities (plan §9.5–9.6); `thread_count` stays an attribute.
pub fn build_endpoint_graph(inputs: &EndpointGraphInputs) -> GraphModel {
    let generated_at = inputs.generated_at_ms;
    let (mut graph, connection_owners) =
        build_base_topology(&inputs.processes, &inputs.connections);
    let host_id = graph_ids::host(&inputs.host_id);
    let running = inputs.processes.iter().filter(|p| p.is_active()).count();

    graph.add_entity(
        Entity::new(host_id.clone(), entity_kinds::HOST, inputs.host_id.clone()).with_attributes(
            json!({
                "host_id": inputs.host_id,
                "hostname": inputs.host_id,
                "process_count": inputs.processes.len(),
                "running_process_count": running,
                "connection_count": inputs.connections.len(),
                "service_count": inputs.services.len(),
                "observed_at_ms": generated_at,
            }),
        ),
    );

    // -- Device groups -------------------------------------------------
    let processes_group = add_group(
        &mut graph,
        "Processes",
        group_kinds::PROCESSES,
        entity_kinds::PROCESS_INSTANCE,
        None,
        inputs.processes.iter().map(process_member).collect(),
        json!({
            "running_count": running,
            "exited_count": inputs.processes.len() - running,
        }),
    );
    let unattributed_connections = inputs
        .connections
        .iter()
        .filter(|c| !connection_owners.contains_key(&c.id))
        .count();
    let network_group = add_group(
        &mut graph,
        "Network",
        group_kinds::NETWORK,
        entity_kinds::CONNECTION,
        None,
        inputs.connections.iter().map(connection_member).collect(),
        json!({ "unattributed_count": unattributed_connections }),
    );
    let services_group = add_group(
        &mut graph,
        "Services",
        group_kinds::SERVICES,
        entity_kinds::SERVICE,
        None,
        inputs
            .services
            .iter()
            .map(|s| GroupMember {
                id: graph_ids::service(&s.name),
                valid_from: None,
                valid_to: None,
                observed_at: generated_at,
            })
            .collect(),
        json!({
            "availability": if inputs.services_available { "available" } else { "unavailable" },
            "status_detail": inputs.services_status_detail,
        }),
    );
    for group in [&processes_group, &network_group, &services_group] {
        add_contains(&mut graph, &host_id, group, generated_at);
    }

    // -- Files (deduplicated by path; latest activity wins) ------------
    let mut files_by_path: BTreeMap<&str, Vec<&FileGraphInput>> = BTreeMap::new();
    for file in &inputs.files {
        files_by_path
            .entry(file.path.as_str())
            .or_default()
            .push(file);
    }
    let known_processes: std::collections::HashSet<&str> = inputs
        .processes
        .iter()
        .map(|p| p.instance_id.as_str())
        .collect();
    let mut file_members: Vec<GroupMember> = Vec::new();
    let mut attributed_files: BTreeMap<String, Vec<GroupMember>> = BTreeMap::new();
    let mut unattributed_files = 0usize;
    for (path, activities) in &files_by_path {
        let latest = activities
            .iter()
            .max_by_key(|a| a.observed_at_ms)
            .expect("non-empty");
        let first_observed = activities
            .iter()
            .map(|a| a.observed_at_ms)
            .min()
            .unwrap_or(latest.observed_at_ms);
        let file_id = graph_ids::file(path);
        let label = path
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(path)
            .to_string();
        // Reliable attribution only: a known process instance AND a
        // non-unknown attribution. Anything else stays unattributed.
        let owner = latest
            .associated_process_instance_id
            .as_deref()
            .filter(|id| known_processes.contains(id))
            .filter(|_| latest.attribution != Attribution::Unknown);
        if owner.is_none() {
            unattributed_files += 1;
        }
        graph.add_entity(
            Entity::new(file_id.clone(), entity_kinds::FILE, label).with_attributes(json!({
                "path": path,
                "action": latest.action,
                "size_bytes": latest.size_bytes,
                "modified_at_ms": latest.modified_at_ms,
                "first_observed_at_ms": first_observed,
                "last_observed_at_ms": latest.observed_at_ms,
                "activity_count": activities.len(),
                "associated_process_instance_id": owner,
                "attribution": if owner.is_some() {
                    latest.attribution.as_str()
                } else {
                    Attribution::Unknown.as_str()
                },
            })),
        );
        let member = GroupMember {
            id: file_id.clone(),
            valid_from: Some(first_observed),
            valid_to: None,
            observed_at: latest.observed_at_ms,
        };
        if let Some(owner_id) = owner {
            // Mutation actions are writes; inventory/metadata sightings
            // are correlation only. Reads are never claimed: the file
            // watcher does not observe them.
            let kind = match latest.action.as_str() {
                "created" | "modified" | "deleted" | "renamed" => relationship_kinds::WRITES_FILE,
                _ => relationship_kinds::CORRELATED_WITH,
            };
            let mut rel = Relationship::new(owner_id.to_string(), file_id.clone(), kind);
            rel.id = format!("rel:{}:{owner_id}->{file_id}", kind.to_ascii_lowercase());
            rel.valid_from = Some(first_observed);
            rel.observed_at = latest.observed_at_ms;
            rel.confidence = latest.attribution.default_confidence();
            rel.attribution_method = if latest.attribution == Attribution::Exact {
                attribution_methods::OBSERVED.to_string()
            } else {
                attribution_methods::CORRELATION.to_string()
            };
            graph.add_relationship(rel);
            attributed_files
                .entry(owner_id.to_string())
                .or_default()
                .push(member.clone());
        }
        file_members.push(member);
    }
    let files_group = add_group(
        &mut graph,
        "Files",
        group_kinds::FILES,
        entity_kinds::FILE,
        None,
        file_members,
        json!({
            "unattributed_count": unattributed_files,
            "status_detail": inputs.files_status_detail,
        }),
    );
    add_contains(&mut graph, &host_id, &files_group, generated_at);

    // -- Services -------------------------------------------------------
    let service_ids: std::collections::HashSet<String> = inputs
        .services
        .iter()
        .map(|s| graph_ids::service(&s.name))
        .collect();
    for service in &inputs.services {
        let service_id = graph_ids::service(&service.name);
        let pid = service.pid.filter(|pid| *pid != 0);
        // PID-supported hosting edge only when exactly one alive
        // process instance carries the PID (PID reuse stays honest).
        let candidates: Vec<&ProcessInstance> = match pid {
            Some(pid) => inputs
                .processes
                .iter()
                .filter(|p| p.pid == pid && p.is_active())
                .collect(),
            None => Vec::new(),
        };
        let (host_process, process_attribution) = match candidates.as_slice() {
            [only] => (Some(only.instance_id.clone()), "pid_match"),
            [] => (None, "unknown"),
            _ => (None, "ambiguous_pid"),
        };
        graph.add_entity(
            Entity::new(
                service_id.clone(),
                service.entity_kind.clone(),
                service.display_name.clone(),
            )
            .with_attributes(json!({
                "name": service.name,
                "display_name": service.display_name,
                "state": service.state,
                "status": service.state,
                "start_type": service.start_type,
                "pid": pid,
                "binary_path": service.binary_path,
                "dependencies": service.dependencies,
                "process_instance_id": host_process,
                "process_attribution": process_attribution,
                "attribution": if host_process.is_some() { "inferred" } else { "unknown" },
                "observed_at_ms": generated_at,
            })),
        );
        if let Some(process_id) = &host_process {
            let mut rel = Relationship::new(
                process_id.clone(),
                service_id.clone(),
                relationship_kinds::HOSTS_SERVICE,
            );
            rel.id = format!("rel:hosts_service:{process_id}->{service_id}");
            rel.observed_at = generated_at;
            rel.confidence = CONFIDENCE_INFERRED;
            rel.attribution_method = attribution_methods::PID_MATCH.to_string();
            graph.add_relationship(rel);
        }
        for dependency in &service.dependencies {
            let dependency_id = graph_ids::service(dependency);
            if service_ids.contains(&dependency_id) && dependency_id != service_id {
                let mut rel = Relationship::new(
                    service_id.clone(),
                    dependency_id.clone(),
                    relationship_kinds::DEPENDS_ON,
                );
                rel.id = format!("rel:depends_on:{service_id}->{dependency_id}");
                rel.observed_at = generated_at;
                graph.add_relationship(rel);
            }
        }
    }

    // -- Scoped process groups + resource nodes -------------------------
    let mut children: BTreeMap<String, Vec<GroupMember>> = BTreeMap::new();
    for process in &inputs.processes {
        if let Some(parent) = &process.parent_instance_id {
            if known_processes.contains(parent.as_str()) {
                children
                    .entry(parent.clone())
                    .or_default()
                    .push(process_member(process));
            }
        }
    }
    let mut owned_connections: BTreeMap<String, Vec<GroupMember>> = BTreeMap::new();
    for connection in &inputs.connections {
        if let Some(owner) = connection_owners.get(&connection.id) {
            owned_connections
                .entry(owner.clone())
                .or_default()
                .push(connection_member(connection));
        }
    }
    for process in &inputs.processes {
        let pid = &process.instance_id;
        if let Some(members) = children.remove(pid) {
            let group_id = add_group(
                &mut graph,
                "Child Processes",
                group_kinds::CHILD_PROCESSES,
                entity_kinds::PROCESS_INSTANCE,
                Some(pid),
                members,
                json!({}),
            );
            add_contains(&mut graph, pid, &group_id, generated_at);
        }
        if let Some(members) = owned_connections.remove(pid) {
            let protocols: Vec<&str> = {
                let mut seen: Vec<&str> = Vec::new();
                for connection in &inputs.connections {
                    if connection_owners.get(&connection.id) == Some(pid)
                        && !seen.contains(&connection.protocol.as_str())
                    {
                        seen.push(connection.protocol.as_str());
                    }
                }
                seen
            };
            let group_id = add_group(
                &mut graph,
                "Network",
                group_kinds::NETWORK,
                entity_kinds::CONNECTION,
                Some(pid),
                members,
                json!({ "protocols": protocols }),
            );
            add_contains(&mut graph, pid, &group_id, generated_at);
        }
        if let Some(members) = attributed_files.remove(pid) {
            let group_id = add_group(
                &mut graph,
                "Files",
                group_kinds::FILES,
                entity_kinds::FILE,
                Some(pid),
                members,
                json!({}),
            );
            add_contains(&mut graph, pid, &group_id, generated_at);
        }
        // Process-scoped resource node: values are this process only.
        let resource_id = graph_ids::resource(entity_kinds::PROCESS_INSTANCE, pid);
        graph.add_entity(
            Entity::new(resource_id.clone(), entity_kinds::RESOURCE, "Resources").with_attributes(
                json!({
                    "scope": "process",
                    "scope_entity_id": pid,
                    "cpu_percent": process.cpu_percent,
                    "memory_bytes": process.memory_bytes,
                    "disk_read_bps": process.disk_read_bps,
                    "disk_write_bps": process.disk_write_bps,
                    "net_rx_bps": process.net_rx_bps,
                    "net_tx_bps": process.net_tx_bps,
                    "thread_count": process.thread_count,
                    "observed_at_ms": generated_at,
                }),
            ),
        );
        let mut rel = Relationship::new(
            pid.clone(),
            resource_id.clone(),
            relationship_kinds::CONSUMES_RESOURCE,
        );
        rel.id = format!("rel:consumes_resource:{pid}->{resource_id}");
        rel.valid_from = Some(process.started_at);
        rel.valid_to = process.exited_at;
        rel.observed_at = generated_at;
        graph.add_relationship(rel);
    }

    // Host resource node: explicitly the aggregate of observed
    // processes, never presented as a measured system total.
    let host_resource_id = graph_ids::resource(entity_kinds::HOST, &host_id);
    let sum_u64 =
        |pick: fn(&ProcessInstance) -> u64| inputs.processes.iter().map(pick).sum::<u64>();
    graph.add_entity(
        Entity::new(
            host_resource_id.clone(),
            entity_kinds::RESOURCE,
            "Resources",
        )
        .with_attributes(json!({
            "scope": "host_aggregate_of_observed_processes",
            "scope_entity_id": host_id,
            "process_count": inputs.processes.len(),
            "total_cpu_percent": inputs.processes.iter().map(|p| p.cpu_percent).sum::<f64>(),
            "total_memory_bytes": sum_u64(|p| p.memory_bytes),
            "total_disk_read_bps": sum_u64(|p| p.disk_read_bps),
            "total_disk_write_bps": sum_u64(|p| p.disk_write_bps),
            "total_net_rx_bps": sum_u64(|p| p.net_rx_bps),
            "total_net_tx_bps": sum_u64(|p| p.net_tx_bps),
            "observed_at_ms": generated_at,
        })),
    );
    let mut rel = Relationship::new(
        host_id.clone(),
        host_resource_id.clone(),
        relationship_kinds::CONSUMES_RESOURCE,
    );
    rel.id = format!("rel:consumes_resource:{host_id}->{host_resource_id}");
    rel.observed_at = generated_at;
    rel.confidence = CONFIDENCE_INFERRED;
    rel.attribution_method = attribution_methods::CORRELATION.to_string();
    graph.add_relationship(rel);

    graph.refresh_group_counts(false);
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
