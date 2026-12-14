//! Generic graph-neighborhood query (graph-first plan §8): bounded,
//! filtered, timestamp-aware BFS from one center entity.
//!
//! Grouping rule: expanding a process represents its child processes,
//! connections and attributed files by their scoped group nodes
//! (`group:child_processes:<id>`, `group:network:<id>`,
//! `group:files:<id>`) instead of listing every member — that is the
//! Device → Processes → process → Network → connection drill-down.
//! Explicitly filtering by the member entity kind (or by a relationship
//! kind that excludes `CONTAINS`) disables suppression for that kind.
//! Expanding a group lists its members. A member never bounces back to
//! a group that contains it; Back/breadcrumb own upward navigation.

use crate::GraphModel;
use ei_common::{
    entity_kinds, graph_ids, group_kinds, relationship_kinds, GraphEntity, GraphNeighborhood,
    GraphNeighborhoodRequest, GraphRelationship, DEVICE_CENTER_ALIAS, MAX_GRAPH_DEPTH,
};
use std::collections::{BTreeMap, HashSet};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphError {
    UnknownEntity(String),
    InvalidDepth(u32),
    UntypedEntity(String),
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownEntity(id) => write!(f, "unknown graph entity: {id}"),
            Self::InvalidDepth(depth) => {
                write!(f, "graph depth {depth} exceeds maximum {MAX_GRAPH_DEPTH}")
            }
            Self::UntypedEntity(id) => {
                write!(f, "graph entity {id} has a kind outside the typed contract")
            }
        }
    }
}

impl std::error::Error for GraphError {}

fn kind_rank(kind: &str) -> usize {
    match kind {
        entity_kinds::HOST => 0,
        entity_kinds::GROUP => 1,
        entity_kinds::PROCESS_INSTANCE => 2,
        entity_kinds::SERVICE | entity_kinds::DRIVER => 3,
        entity_kinds::CONNECTION => 4,
        entity_kinds::NETWORK_ENDPOINT => 5,
        entity_kinds::FILE => 6,
        entity_kinds::RESOURCE => 7,
        _ => 8,
    }
}

impl GraphModel {
    /// Resolves a requested center: empty or `device` means the host
    /// root entity, whatever its concrete id is.
    fn resolve_center(&self, requested: &str) -> Option<String> {
        if requested.is_empty() || requested == DEVICE_CENTER_ALIAS {
            return self
                .entities
                .values()
                .find(|e| e.kind == entity_kinds::HOST)
                .map(|e| e.id.clone());
        }
        self.entities
            .contains_key(requested)
            .then(|| requested.to_string())
    }

    /// Bounded neighborhood of one center entity. See module docs for
    /// the grouping rule and `GraphNeighborhood` for counts semantics.
    pub fn neighborhood(
        &self,
        request: &GraphNeighborhoodRequest,
        generated_at: i64,
    ) -> Result<GraphNeighborhood, GraphError> {
        let depth = request.effective_depth();
        if depth > MAX_GRAPH_DEPTH {
            return Err(GraphError::InvalidDepth(depth));
        }
        let limit = request.effective_limit();
        let scoped;
        let graph = match request.at_ms {
            Some(at_ms) => {
                scoped = self.topology_at(at_ms);
                &scoped
            }
            None => self,
        };
        let center_id = graph
            .resolve_center(&request.center_entity_id)
            .ok_or_else(|| GraphError::UnknownEntity(request.center_entity_id.clone()))?;

        let rel_filter: HashSet<&str> = request
            .relationship_kinds
            .iter()
            .map(|k| k.as_str())
            .collect();
        let entity_filter: HashSet<&str> =
            request.entity_kinds.iter().map(|k| k.as_str()).collect();
        let rel_allowed = |kind: &str| rel_filter.is_empty() || rel_filter.contains(kind);
        let entity_allowed = |kind: &str| entity_filter.is_empty() || entity_filter.contains(kind);

        // BFS collecting every discovered neighbor (ids only) before the
        // limit is applied, so total/omitted counts are exact.
        let mut discovered: Vec<(u32, String)> = Vec::new();
        let mut visited: HashSet<String> = HashSet::from([center_id.clone()]);
        let mut suppressed_edges: HashSet<String> = HashSet::new();
        let mut frontier = vec![center_id.clone()];
        for level in 1..=depth {
            let mut level_candidates: Vec<String> = Vec::new();
            for node_id in &frontier {
                let Some(node) = graph.entity(node_id) else {
                    continue;
                };
                // Scoped groups representing this process's members.
                let scoped_groups: Vec<(String, &str, &[&str])> =
                    if node.kind == entity_kinds::PROCESS_INSTANCE {
                        vec![
                            (
                                graph_ids::scoped_group(group_kinds::CHILD_PROCESSES, node_id),
                                entity_kinds::PROCESS_INSTANCE,
                                &[relationship_kinds::PARENT_OF][..],
                            ),
                            (
                                graph_ids::scoped_group(group_kinds::NETWORK, node_id),
                                entity_kinds::CONNECTION,
                                &[relationship_kinds::CONNECTS_TO][..],
                            ),
                            (
                                graph_ids::scoped_group(group_kinds::FILES, node_id),
                                entity_kinds::FILE,
                                &[
                                    relationship_kinds::READS_FILE,
                                    relationship_kinds::WRITES_FILE,
                                    relationship_kinds::CORRELATED_WITH,
                                ][..],
                            ),
                        ]
                    } else {
                        Vec::new()
                    };
                let group_present = |group_id: &str| {
                    graph.entity(group_id).is_some()
                        && rel_allowed(relationship_kinds::CONTAINS)
                        && entity_allowed(entity_kinds::GROUP)
                };
                for rel in graph.relationships_for(node_id) {
                    if !rel_allowed(&rel.kind) {
                        continue;
                    }
                    let other_id = if rel.from == *node_id {
                        &rel.to
                    } else {
                        &rel.from
                    };
                    let Some(other) = graph.entity(other_id) else {
                        continue;
                    };
                    if !entity_allowed(&other.kind) {
                        continue;
                    }
                    // A member does not bounce back to a containing
                    // group (device groups and scoped groups alike),
                    // unless groups were explicitly requested. The
                    // group itself keeps its scope neighbor: expanding
                    // `group:network:<proc>` shows the process.
                    if other.kind == entity_kinds::GROUP
                        && rel.kind == relationship_kinds::CONTAINS
                        && rel.to == *node_id
                        && !entity_filter.contains(entity_kinds::GROUP)
                    {
                        suppressed_edges.insert(rel.id.clone());
                        continue;
                    }
                    // Process members are represented by scoped groups.
                    let represented = scoped_groups.iter().any(|(group_id, member_kind, kinds)| {
                        other.kind == *member_kind
                            && kinds.contains(&rel.kind.as_str())
                            && rel.from == *node_id
                            && group_present(group_id)
                            && !entity_filter.contains(member_kind)
                    });
                    if represented {
                        suppressed_edges.insert(rel.id.clone());
                        continue;
                    }
                    if visited.insert(other_id.clone()) {
                        level_candidates.push(other_id.clone());
                    }
                }
            }
            // Deterministic order: kind, running-before-exited, label, id.
            level_candidates.sort_by(|a, b| {
                let (ea, eb) = (graph.entity(a), graph.entity(b));
                let key = |e: Option<&ei_common::Entity>| {
                    let e = e.expect("candidate exists");
                    let status_rank = match e
                        .attributes
                        .get("status")
                        .and_then(serde_json::Value::as_str)
                    {
                        Some("running") => 0usize,
                        _ => 1usize,
                    };
                    (
                        kind_rank(&e.kind),
                        status_rank,
                        e.label.to_ascii_lowercase(),
                        e.id.clone(),
                    )
                };
                key(ea).cmp(&key(eb))
            });
            for id in &level_candidates {
                discovered.push((level, id.clone()));
            }
            frontier = level_candidates;
            if frontier.is_empty() {
                break;
            }
        }

        let total_neighbors = discovered.len();
        let returned: Vec<String> = discovered
            .into_iter()
            .take(limit)
            .map(|(_, id)| id)
            .collect();
        let omitted = total_neighbors - returned.len();
        let returned_set: HashSet<&str> = returned.iter().map(String::as_str).collect();

        let center = GraphEntity::from_entity(
            graph
                .entity(&center_id)
                .ok_or_else(|| GraphError::UnknownEntity(center_id.clone()))?,
        )
        .ok_or_else(|| GraphError::UntypedEntity(center_id.clone()))?;
        let mut entities = Vec::with_capacity(returned.len());
        for id in &returned {
            let entity = graph
                .entity(id)
                .ok_or_else(|| GraphError::UnknownEntity(id.clone()))?;
            entities.push(
                GraphEntity::from_entity(entity)
                    .ok_or_else(|| GraphError::UntypedEntity(id.clone()))?,
            );
        }

        let mut relationships: Vec<GraphRelationship> = graph
            .relationships
            .iter()
            .filter(|rel| {
                rel_allowed(&rel.kind)
                    && !suppressed_edges.contains(&rel.id)
                    && (rel.from == center_id || returned_set.contains(rel.from.as_str()))
                    && (rel.to == center_id || returned_set.contains(rel.to.as_str()))
            })
            .filter_map(GraphRelationship::from_relationship)
            .collect();
        relationships.sort_by(|a, b| a.id.cmp(&b.id));

        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        counts.insert("entities".into(), entities.len());
        counts.insert("relationships".into(), relationships.len());
        counts.insert("total_neighbors".into(), total_neighbors);
        counts.insert("returned_neighbors".into(), entities.len());
        counts.insert("omitted_neighbors".into(), omitted);
        for entity in &entities {
            *counts
                .entry(format!("kind:{}", entity.kind.as_str()))
                .or_default() += 1;
        }

        Ok(GraphNeighborhood {
            center,
            entities,
            relationships,
            counts,
            truncated: omitted > 0,
            generated_at,
            depth,
            at_ms: request.at_ms,
            limit,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{build_endpoint_graph, EndpointGraphInputs, FileGraphInput, ServiceGraphInput};
    use ei_common::{
        Attribution, ConnectionRecord, GraphEntityKind, GraphRelationshipKind, ProcessInstance,
    };

    const GENERATED_AT: i64 = 10_000;

    fn process(id: &str, pid: u32, parent: Option<&str>, started: i64) -> ProcessInstance {
        let mut p = ProcessInstance::new(id, pid, format!("{id}.exe"), started);
        p.parent_instance_id = parent.map(str::to_string);
        p
    }

    fn fixture() -> GraphModel {
        let mut conn = ConnectionRecord::new("conn-1", "tcp", "10.0.0.2", 51_000);
        conn.process_instance_id = Some("proc-2".into());
        conn.pid = Some(11);
        conn.remote_addr = Some("93.184.216.34".into());
        conn.remote_port = Some(443);
        conn.first_seen = 300;
        conn.last_seen = 9_000;
        conn.attribution = Attribution::Exact;
        build_endpoint_graph(&EndpointGraphInputs {
            host_id: "DESKTOP-TEST".into(),
            processes: vec![
                process("proc-1", 10, None, 100),
                process("proc-2", 11, Some("proc-1"), 200),
                process("proc-3", 12, Some("proc-2"), 250),
            ],
            connections: vec![conn],
            services: vec![ServiceGraphInput {
                name: "Spooler".into(),
                display_name: "Print Spooler".into(),
                entity_kind: entity_kinds::SERVICE.into(),
                state: "running".into(),
                start_type: "automatic".into(),
                pid: Some(11),
                binary_path: None,
                dependencies: vec![],
            }],
            services_available: true,
            services_status_detail: "test".into(),
            files: vec![
                FileGraphInput {
                    path: r"C:\work\owned.txt".into(),
                    action: "modified".into(),
                    size_bytes: Some(10),
                    modified_at_ms: Some(400),
                    observed_at_ms: 400,
                    associated_process_instance_id: Some("proc-2".into()),
                    attribution: Attribution::Exact,
                },
                FileGraphInput {
                    path: r"C:\work\mystery.txt".into(),
                    action: "modified".into(),
                    size_bytes: Some(10),
                    modified_at_ms: Some(400),
                    observed_at_ms: 400,
                    associated_process_instance_id: None,
                    attribution: Attribution::Unknown,
                },
            ],
            files_status_detail: "test".into(),
            generated_at_ms: GENERATED_AT,
        })
    }

    fn query(graph: &GraphModel, center: &str) -> GraphNeighborhood {
        graph
            .neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: center.into(),
                    ..Default::default()
                },
                GENERATED_AT,
            )
            .unwrap()
    }

    fn ids(neighborhood: &GraphNeighborhood) -> Vec<&str> {
        neighborhood
            .entities
            .iter()
            .map(|e| e.id.as_str())
            .collect()
    }

    #[test]
    fn device_root_shows_groups_with_counts() {
        let graph = fixture();
        let root = query(&graph, "");
        assert_eq!(root.center.kind, GraphEntityKind::Host);
        assert_eq!(root.center.id, "host:DESKTOP-TEST");
        let found = ids(&root);
        for expected in [
            "group:processes",
            "group:network",
            "group:files",
            "group:services",
            "resource:host:host:DESKTOP-TEST",
        ] {
            assert!(found.contains(&expected), "{expected} in {found:?}");
        }
        let processes = root
            .entities
            .iter()
            .find(|e| e.id == "group:processes")
            .unwrap();
        assert!(processes.is_group);
        assert_eq!(processes.member_count, Some(3));
        let files = root
            .entities
            .iter()
            .find(|e| e.id == "group:files")
            .unwrap();
        assert_eq!(files.attributes["unattributed_count"], 1);
        assert!(!root.truncated);
        // The `device` alias resolves to the same root.
        assert_eq!(query(&graph, "device").center.id, root.center.id);
    }

    #[test]
    fn drill_down_device_processes_process_network_connection_endpoint() {
        let graph = fixture();
        let processes = query(&graph, "group:processes");
        assert!(ids(&processes).contains(&"proc-2"));

        let process = query(&graph, "proc-2");
        let found = ids(&process);
        for expected in [
            "proc-1",                       // parent, shown directly
            "group:child_processes:proc-2", // children grouped
            "group:network:proc-2",         // connections grouped
            "group:files:proc-2",           // attributed files grouped
            "service:Spooler",              // PID-supported hosting
            "resource:process_instance:proc-2",
        ] {
            assert!(found.contains(&expected), "{expected} in {found:?}");
        }
        for absent in [
            "proc-3",
            "conn-1",
            "group:processes",
            r"file:C:\work\owned.txt",
        ] {
            assert!(!found.contains(&absent), "{absent} must be grouped away");
        }
        let hosts = process
            .relationships
            .iter()
            .find(|r| r.kind == GraphRelationshipKind::HostsService)
            .expect("hosts_service edge");
        assert_eq!(hosts.attribution_method, "pid_match");
        assert!(hosts.confidence < 1.0);

        let network = query(&graph, "group:network:proc-2");
        assert!(ids(&network).contains(&"conn-1"));
        assert!(ids(&network).contains(&"proc-2"), "scope context kept");

        let connection = query(&graph, "conn-1");
        let found = ids(&connection);
        assert!(found.contains(&"proc-2"));
        assert!(found.contains(&"endpoint:93.184.216.34:443"));
        assert!(!found.iter().any(|id| id.starts_with("group:")));

        let endpoint = query(&graph, "endpoint:93.184.216.34:443");
        assert!(ids(&endpoint).contains(&"conn-1"));
        assert_eq!(
            endpoint.center.attributes["hostname"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn unattributed_file_has_no_process_edge() {
        let graph = fixture();
        let files = query(&graph, "group:files");
        assert!(ids(&files).contains(&r"file:C:\work\mystery.txt"));
        let mystery = query(&graph, r"file:C:\work\mystery.txt");
        assert_eq!(mystery.center.attribution.as_deref(), Some("unknown"));
        assert!(
            mystery
                .relationships
                .iter()
                .all(|r| r.kind == GraphRelationshipKind::Contains),
            "only the derived group edge may touch an unattributed file"
        );
    }

    #[test]
    fn filters_and_depth_two() {
        let graph = fixture();
        // Explicit entity-kind filter disables grouping suppression.
        let direct = graph
            .neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: "proc-2".into(),
                    entity_kinds: vec![GraphEntityKind::Connection],
                    ..Default::default()
                },
                GENERATED_AT,
            )
            .unwrap();
        assert_eq!(ids(&direct), vec!["conn-1"]);

        // Relationship filter excluding CONTAINS also reaches members.
        let by_rel = graph
            .neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: "proc-2".into(),
                    relationship_kinds: vec![GraphRelationshipKind::ConnectsTo],
                    ..Default::default()
                },
                GENERATED_AT,
            )
            .unwrap();
        assert!(ids(&by_rel).contains(&"conn-1"));
        assert!(!ids(&by_rel).contains(&"group:network:proc-2"));

        // Depth 2 reaches the connection through its group, without the
        // suppressed direct process->connection edge reappearing.
        let deep = graph
            .neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: "proc-2".into(),
                    depth: 2,
                    ..Default::default()
                },
                GENERATED_AT,
            )
            .unwrap();
        assert!(ids(&deep).contains(&"conn-1"));
        assert!(deep
            .relationships
            .iter()
            .all(|r| { !(r.from == "proc-2" && r.to == "conn-1") }));
        assert!(graph
            .neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: "proc-2".into(),
                    depth: MAX_GRAPH_DEPTH + 1,
                    ..Default::default()
                },
                GENERATED_AT,
            )
            .is_err());
    }

    #[test]
    fn limit_truncates_with_exact_counts() {
        let graph = fixture();
        let limited = graph
            .neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: "group:processes".into(),
                    limit: 2,
                    ..Default::default()
                },
                GENERATED_AT,
            )
            .unwrap();
        assert_eq!(limited.entities.len(), 2);
        assert!(limited.truncated);
        // 3 processes + host scope neighbor.
        assert_eq!(limited.counts["total_neighbors"], 4);
        assert_eq!(limited.counts["omitted_neighbors"], 2);
        assert_eq!(limited.counts["returned_neighbors"], 2);
    }

    #[test]
    fn historical_at_ms_uses_temporal_validity() {
        let graph = fixture();
        let at = |center: &str, at_ms: i64| {
            graph.neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: center.into(),
                    at_ms: Some(at_ms),
                    ..Default::default()
                },
                GENERATED_AT,
            )
        };
        // Before proc-2 existed: parent has no child group, and the
        // child itself is unknown at that instant.
        let early = at("proc-1", 150).unwrap();
        assert!(!ids(&early).contains(&"group:child_processes:proc-1"));
        assert!(matches!(
            at("proc-2", 150),
            Err(GraphError::UnknownEntity(_))
        ));
        // During the connection window it is reachable; after it, not.
        assert!(at("conn-1", 500).is_ok());
        assert!(at("conn-1", 9_500).is_err());
        // Group member counts are recomputed for the instant.
        let root_then = at("", 150).unwrap();
        let processes = root_then
            .entities
            .iter()
            .find(|e| e.id == "group:processes")
            .unwrap();
        assert_eq!(processes.member_count, Some(1));
    }

    #[test]
    fn unknown_entity_is_an_error_not_an_empty_graph() {
        let graph = fixture();
        assert!(matches!(
            graph.neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: "proc-nope".into(),
                    ..Default::default()
                },
                GENERATED_AT,
            ),
            Err(GraphError::UnknownEntity(_))
        ));
    }

    #[test]
    fn pid_reuse_instances_stay_distinct() {
        let mut first = process("proc-a", 42, None, 100);
        first.exited_at = Some(200);
        first.status = "exited".into();
        let second = process("proc-b", 42, None, 300);
        let mut conn = ConnectionRecord::new("conn-a", "tcp", "10.0.0.2", 51_000);
        conn.process_instance_id = Some("proc-a".into());
        conn.pid = Some(42);
        conn.first_seen = 120;
        conn.last_seen = 180;
        conn.attribution = Attribution::Exact;
        let graph = build_endpoint_graph(&EndpointGraphInputs {
            host_id: "H".into(),
            processes: vec![first, second],
            connections: vec![conn],
            services: vec![ServiceGraphInput {
                name: "Ambiguous".into(),
                display_name: "Ambiguous".into(),
                entity_kind: entity_kinds::SERVICE.into(),
                state: "running".into(),
                start_type: "manual".into(),
                pid: Some(42),
                binary_path: None,
                dependencies: vec![],
            }],
            services_available: true,
            services_status_detail: "test".into(),
            files: vec![],
            files_status_detail: "test".into(),
            generated_at_ms: GENERATED_AT,
        });
        // The connection belongs to the exited instance only.
        let a = query(&graph, "proc-a");
        assert!(ids(&a).contains(&"group:network:proc-a"));
        let b = query(&graph, "proc-b");
        assert!(!ids(&b).contains(&"group:network:proc-b"));
        assert!(!ids(&b).contains(&"conn-a"));
        // Only proc-b is alive with pid 42, so hosting resolves to it.
        assert!(ids(&b).contains(&"service:Ambiguous"));
        assert!(!ids(&a).contains(&"service:Ambiguous"));
    }

    #[test]
    fn neighborhood_is_bounded_at_2500_processes() {
        let processes: Vec<ProcessInstance> = (0..2_500)
            .map(|i| {
                process(
                    &format!("proc-{i}"),
                    10_000 + i as u32,
                    None,
                    100 + i as i64,
                )
            })
            .collect();
        let graph = build_endpoint_graph(&EndpointGraphInputs {
            host_id: "H".into(),
            processes,
            connections: vec![],
            services: vec![],
            services_available: false,
            services_status_detail: "test".into(),
            files: vec![],
            files_status_detail: "test".into(),
            generated_at_ms: GENERATED_AT,
        });
        let root = query(&graph, "");
        let processes = root
            .entities
            .iter()
            .find(|e| e.id == "group:processes")
            .unwrap();
        assert_eq!(processes.member_count, Some(2_500));
        let members = query(&graph, "group:processes");
        assert_eq!(
            members.entities.len(),
            ei_common::DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT
        );
        assert!(members.truncated);
        assert_eq!(members.counts["total_neighbors"], 2_501);
        let payload = serde_json::to_string(&members).unwrap();
        assert!(
            payload.len() < 1_000_000,
            "bounded neighborhood payload, got {} bytes",
            payload.len()
        );
    }
    #[test]
    fn dense_connection_neighborhood_is_bounded_at_2500_connections() {
        // Plan §16.4: large connection counts / dense direct
        // neighborhood. One process owns 2,500 connections; expanding
        // the process shows only its scoped Network group, and opening
        // that group returns a bounded page with exact counts.
        const CONNECTION_COUNT: usize = 2_500;
        let connections: Vec<ConnectionRecord> = (0..CONNECTION_COUNT)
            .map(|i| {
                let mut conn = ConnectionRecord::new(
                    format!("conn-{i}"),
                    "tcp",
                    "10.0.0.2",
                    10_000 + i as u16,
                );
                conn.process_instance_id = Some("proc-1".into());
                conn.pid = Some(10);
                conn.remote_addr = Some("93.184.216.34".into());
                conn.remote_port = Some(443);
                conn.first_seen = 300;
                conn.last_seen = 9_000;
                conn.attribution = Attribution::Exact;
                conn
            })
            .collect();
        let graph = build_endpoint_graph(&EndpointGraphInputs {
            host_id: "H".into(),
            processes: vec![process("proc-1", 10, None, 100)],
            connections,
            services: vec![],
            services_available: false,
            services_status_detail: "test".into(),
            files: vec![],
            files_status_detail: "test".into(),
            generated_at_ms: GENERATED_AT,
        });
        // Process graph: connections collapse into the Network group.
        let proc_graph = query(&graph, "proc-1");
        assert!(ids(&proc_graph).contains(&"group:network:proc-1"));
        assert!(
            proc_graph.entities.len() < 10,
            "process neighborhood stays small, got {}",
            proc_graph.entities.len()
        );
        // Network group: bounded page, exact total/omitted counts.
        let members = query(&graph, "group:network:proc-1");
        assert_eq!(
            members.entities.len(),
            ei_common::DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT
        );
        assert!(members.truncated);
        assert_eq!(
            members.counts["total_neighbors"],
            CONNECTION_COUNT + 1,
            "2,500 connections plus the scoped process"
        );
        assert_eq!(
            members.counts["omitted_neighbors"],
            CONNECTION_COUNT + 1 - ei_common::DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT
        );
        let payload = serde_json::to_string(&members).unwrap();
        assert!(
            payload.len() < 1_000_000,
            "bounded dense-neighborhood payload, got {} bytes",
            payload.len()
        );
        // Repeated queries are deterministic (back/forward re-entry).
        let again = query(&graph, "group:network:proc-1");
        assert_eq!(ids(&members), ids(&again));
    }
}
