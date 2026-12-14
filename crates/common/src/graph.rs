//! Typed graph-first contracts (graph-first redesign plan §4, §8).
//!
//! These are the core wire contracts for `graph_neighborhood`. They are
//! strongly typed: entity/relationship kinds are enums, never free-form
//! records. `attributes` is the only extensible part and carries
//! kind-specific summary fields documented in
//! `contracts/json-schema/query-payloads.md` and
//! `docs/GRAPH_ENTITY_VISUAL_MAPPING.md`.

use crate::{entity_kinds, relationship_kinds, Entity, Relationship};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Default exploration depth: direct neighbors only (plan §8.1).
pub const DEFAULT_GRAPH_DEPTH: u32 = 1;
/// Maximum BFS depth a neighborhood query may request. Bounds traversal
/// and response size; deeper exploration is progressive, one click at a
/// time (plan §7.3).
pub const MAX_GRAPH_DEPTH: u32 = 3;
/// Default maximum neighbor entities returned (center excluded).
pub const DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT: usize = 100;
/// Hard cap on neighbor entities per response, however large the graph.
/// Group nodes carry true `member_count`s, so truncation is never silent.
pub const MAX_GRAPH_NEIGHBORHOOD_LIMIT: usize = 1_000;

/// Well-known center alias resolving to the device/host root entity.
/// An empty `center_entity_id` means the same thing.
pub const DEVICE_CENTER_ALIAS: &str = "device";

/// Group kinds carried in a group entity's `attributes.group_kind`.
/// A group is a derived UI grouping, never a persisted OS entity.
pub mod group_kinds {
    pub const PROCESSES: &str = "processes";
    pub const CHILD_PROCESSES: &str = "child_processes";
    pub const NETWORK: &str = "network";
    pub const FILES: &str = "files";
    pub const SERVICES: &str = "services";
}

/// Stable graph entity id constructors. Ids are opaque to clients except
/// for these documented prefixes; clients must navigate by the exact id
/// returned, never by reconstructing ids from PIDs or names.
pub mod graph_ids {
    pub const HOST_PREFIX: &str = "host:";
    pub const GROUP_PREFIX: &str = "group:";
    pub const SERVICE_PREFIX: &str = "service:";
    pub const FILE_PREFIX: &str = "file:";
    pub const ENDPOINT_PREFIX: &str = "endpoint:";
    pub const RESOURCE_PREFIX: &str = "resource:";

    pub fn host(host_id: &str) -> String {
        format!("{HOST_PREFIX}{host_id}")
    }
    /// Device-scoped group, e.g. `group:processes`.
    pub fn device_group(group_kind: &str) -> String {
        format!("{GROUP_PREFIX}{group_kind}")
    }
    /// Entity-scoped group, e.g. `group:network:<process-instance-id>`.
    pub fn scoped_group(group_kind: &str, scope_entity_id: &str) -> String {
        format!("{GROUP_PREFIX}{group_kind}:{scope_entity_id}")
    }
    pub fn service(name: &str) -> String {
        format!("{SERVICE_PREFIX}{name}")
    }
    pub fn file(path: &str) -> String {
        format!("{FILE_PREFIX}{path}")
    }
    pub fn endpoint(address: &str, port: u16) -> String {
        format!("{ENDPOINT_PREFIX}{address}:{port}")
    }
    /// Resource node scoped to one entity, e.g.
    /// `resource:process_instance:<id>` or `resource:host:<host-id>`.
    pub fn resource(scope_kind: &str, scope_entity_id: &str) -> String {
        format!("{RESOURCE_PREFIX}{scope_kind}:{scope_entity_id}")
    }
}

/// Graph entity kinds (plan §4). The first block is the plan's list;
/// detection/investigation/policy/evidence/collector are retained from
/// the existing domain model so no existing entity becomes untyped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphEntityKind {
    Host,
    ProcessInstance,
    Executable,
    Thread,
    Module,
    Handle,
    MemoryRegion,
    File,
    RegistryKey,
    Service,
    Driver,
    Device,
    NetworkInterface,
    Socket,
    Connection,
    NetworkFlow,
    DnsObservation,
    NetworkEndpoint,
    PacketObservation,
    Resource,
    Event,
    Group,
    Detection,
    Investigation,
    Policy,
    Evidence,
    Collector,
}

impl GraphEntityKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Host => entity_kinds::HOST,
            Self::ProcessInstance => entity_kinds::PROCESS_INSTANCE,
            Self::Executable => entity_kinds::EXECUTABLE,
            Self::Thread => entity_kinds::THREAD,
            Self::Module => entity_kinds::MODULE,
            Self::Handle => entity_kinds::HANDLE,
            Self::MemoryRegion => entity_kinds::MEMORY_REGION,
            Self::File => entity_kinds::FILE,
            Self::RegistryKey => entity_kinds::REGISTRY_KEY,
            Self::Service => entity_kinds::SERVICE,
            Self::Driver => entity_kinds::DRIVER,
            Self::Device => entity_kinds::DEVICE,
            Self::NetworkInterface => entity_kinds::NETWORK_INTERFACE,
            Self::Socket => entity_kinds::SOCKET,
            Self::Connection => entity_kinds::CONNECTION,
            Self::NetworkFlow => entity_kinds::NETWORK_FLOW,
            Self::DnsObservation => entity_kinds::DNS_OBSERVATION,
            Self::NetworkEndpoint => entity_kinds::NETWORK_ENDPOINT,
            Self::PacketObservation => entity_kinds::PACKET_OBSERVATION,
            Self::Resource => entity_kinds::RESOURCE,
            Self::Event => entity_kinds::EVENT,
            Self::Group => entity_kinds::GROUP,
            Self::Detection => entity_kinds::DETECTION,
            Self::Investigation => entity_kinds::INVESTIGATION,
            Self::Policy => entity_kinds::POLICY,
            Self::Evidence => entity_kinds::EVIDENCE,
            Self::Collector => entity_kinds::COLLECTOR,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            entity_kinds::HOST => Self::Host,
            entity_kinds::PROCESS_INSTANCE => Self::ProcessInstance,
            entity_kinds::EXECUTABLE => Self::Executable,
            entity_kinds::THREAD => Self::Thread,
            entity_kinds::MODULE => Self::Module,
            entity_kinds::HANDLE => Self::Handle,
            entity_kinds::MEMORY_REGION => Self::MemoryRegion,
            entity_kinds::FILE => Self::File,
            entity_kinds::REGISTRY_KEY => Self::RegistryKey,
            entity_kinds::SERVICE => Self::Service,
            entity_kinds::DRIVER => Self::Driver,
            entity_kinds::DEVICE => Self::Device,
            entity_kinds::NETWORK_INTERFACE => Self::NetworkInterface,
            entity_kinds::SOCKET => Self::Socket,
            entity_kinds::CONNECTION => Self::Connection,
            entity_kinds::NETWORK_FLOW => Self::NetworkFlow,
            entity_kinds::DNS_OBSERVATION => Self::DnsObservation,
            entity_kinds::NETWORK_ENDPOINT => Self::NetworkEndpoint,
            entity_kinds::PACKET_OBSERVATION => Self::PacketObservation,
            entity_kinds::RESOURCE => Self::Resource,
            entity_kinds::EVENT => Self::Event,
            entity_kinds::GROUP => Self::Group,
            entity_kinds::DETECTION => Self::Detection,
            entity_kinds::INVESTIGATION => Self::Investigation,
            entity_kinds::POLICY => Self::Policy,
            entity_kinds::EVIDENCE => Self::Evidence,
            entity_kinds::COLLECTOR => Self::Collector,
            _ => return None,
        })
    }
}

/// Graph relationship kinds (plan §6 plus the existing domain set and
/// the derived-grouping / service-hosting edges of the redesign).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GraphRelationshipKind {
    #[serde(rename = "PARENT_OF")]
    ParentOf,
    #[serde(rename = "CREATED_BY")]
    CreatedBy,
    #[serde(rename = "CHILD_OF")]
    ChildOf,
    #[serde(rename = "RUNS_AS")]
    RunsAs,
    #[serde(rename = "CONNECTS_TO")]
    ConnectsTo,
    #[serde(rename = "READS_FILE")]
    ReadsFile,
    #[serde(rename = "WRITES_FILE")]
    WritesFile,
    #[serde(rename = "MODIFIES_REGISTRY")]
    ModifiesRegistry,
    #[serde(rename = "LOADS_MODULE")]
    LoadsModule,
    #[serde(rename = "OWNS_HANDLE")]
    OwnsHandle,
    #[serde(rename = "BINDS_SOCKET")]
    BindsSocket,
    #[serde(rename = "LISTENS_ON")]
    ListensOn,
    #[serde(rename = "SENDS_TO")]
    SendsTo,
    #[serde(rename = "RECEIVES_FROM")]
    ReceivesFrom,
    #[serde(rename = "USES_SERVICE")]
    UsesService,
    #[serde(rename = "HOSTS_SERVICE")]
    HostsService,
    #[serde(rename = "DEPENDS_ON")]
    DependsOn,
    #[serde(rename = "CONSUMES_RESOURCE")]
    ConsumesResource,
    #[serde(rename = "OBSERVED_IN")]
    ObservedIn,
    #[serde(rename = "CORRELATED_WITH")]
    CorrelatedWith,
    #[serde(rename = "CONTAINS")]
    Contains,
}

impl GraphRelationshipKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ParentOf => relationship_kinds::PARENT_OF,
            Self::CreatedBy => relationship_kinds::CREATED_BY,
            Self::ChildOf => relationship_kinds::CHILD_OF,
            Self::RunsAs => relationship_kinds::RUNS_AS,
            Self::ConnectsTo => relationship_kinds::CONNECTS_TO,
            Self::ReadsFile => relationship_kinds::READS_FILE,
            Self::WritesFile => relationship_kinds::WRITES_FILE,
            Self::ModifiesRegistry => relationship_kinds::MODIFIES_REGISTRY,
            Self::LoadsModule => relationship_kinds::LOADS_MODULE,
            Self::OwnsHandle => relationship_kinds::OWNS_HANDLE,
            Self::BindsSocket => relationship_kinds::BINDS_SOCKET,
            Self::ListensOn => relationship_kinds::LISTENS_ON,
            Self::SendsTo => relationship_kinds::SENDS_TO,
            Self::ReceivesFrom => relationship_kinds::RECEIVES_FROM,
            Self::UsesService => relationship_kinds::USES_SERVICE,
            Self::HostsService => relationship_kinds::HOSTS_SERVICE,
            Self::DependsOn => relationship_kinds::DEPENDS_ON,
            Self::ConsumesResource => relationship_kinds::CONSUMES_RESOURCE,
            Self::ObservedIn => relationship_kinds::OBSERVED_IN,
            Self::CorrelatedWith => relationship_kinds::CORRELATED_WITH,
            Self::Contains => relationship_kinds::CONTAINS,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            relationship_kinds::PARENT_OF => Self::ParentOf,
            relationship_kinds::CREATED_BY => Self::CreatedBy,
            relationship_kinds::CHILD_OF => Self::ChildOf,
            relationship_kinds::RUNS_AS => Self::RunsAs,
            relationship_kinds::CONNECTS_TO => Self::ConnectsTo,
            relationship_kinds::READS_FILE => Self::ReadsFile,
            relationship_kinds::WRITES_FILE => Self::WritesFile,
            relationship_kinds::MODIFIES_REGISTRY => Self::ModifiesRegistry,
            relationship_kinds::LOADS_MODULE => Self::LoadsModule,
            relationship_kinds::OWNS_HANDLE => Self::OwnsHandle,
            relationship_kinds::BINDS_SOCKET => Self::BindsSocket,
            relationship_kinds::LISTENS_ON => Self::ListensOn,
            relationship_kinds::SENDS_TO => Self::SendsTo,
            relationship_kinds::RECEIVES_FROM => Self::ReceivesFrom,
            relationship_kinds::USES_SERVICE => Self::UsesService,
            relationship_kinds::HOSTS_SERVICE => Self::HostsService,
            relationship_kinds::DEPENDS_ON => Self::DependsOn,
            relationship_kinds::CONSUMES_RESOURCE => Self::ConsumesResource,
            relationship_kinds::OBSERVED_IN => Self::ObservedIn,
            relationship_kinds::CORRELATED_WITH => Self::CorrelatedWith,
            relationship_kinds::CONTAINS => Self::Contains,
            _ => return None,
        })
    }
}

/// One typed graph node (plan §4). `status`, `attribution` and
/// `confidence` are `null` when unknown — never invented.
/// `is_group`/`member_count` mark derived UI groupings explicitly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEntity {
    pub id: String,
    pub kind: GraphEntityKind,
    pub label: String,
    pub attributes: Map<String, Value>,
    pub status: Option<String>,
    pub attribution: Option<String>,
    pub confidence: Option<f64>,
    pub is_group: bool,
    pub member_count: Option<usize>,
}

impl GraphEntity {
    /// Converts the internal graph `Entity`. Returns `None` for a kind
    /// outside the typed contract so callers fail honestly instead of
    /// emitting an untyped node.
    pub fn from_entity(entity: &Entity) -> Option<Self> {
        let kind = GraphEntityKind::parse(&entity.kind)?;
        let attributes = match &entity.attributes {
            Value::Object(map) => map.clone(),
            _ => Map::new(),
        };
        let text = |key: &str| {
            attributes
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        Some(Self {
            id: entity.id.clone(),
            kind,
            label: entity.label.clone(),
            status: text("status").or_else(|| text("state")),
            attribution: text("attribution"),
            confidence: attributes.get("confidence").and_then(Value::as_f64),
            is_group: kind == GraphEntityKind::Group,
            member_count: attributes
                .get("member_count")
                .and_then(Value::as_u64)
                .map(|n| n as usize),
            attributes,
        })
    }
}

/// One typed, temporal graph edge (plan §4, §6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphRelationship {
    pub id: String,
    pub from: String,
    pub to: String,
    pub kind: GraphRelationshipKind,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub observed_at: i64,
    pub confidence: f64,
    pub attribution_method: String,
    pub source_event_id: Option<String>,
}

impl GraphRelationship {
    pub fn from_relationship(relationship: &Relationship) -> Option<Self> {
        Some(Self {
            id: relationship.id.clone(),
            from: relationship.from.clone(),
            to: relationship.to.clone(),
            kind: GraphRelationshipKind::parse(&relationship.kind)?,
            valid_from: relationship.valid_from,
            valid_to: relationship.valid_to,
            observed_at: relationship.observed_at,
            confidence: relationship.confidence,
            attribution_method: relationship.attribution_method.clone(),
            source_event_id: relationship.source_event_id.clone(),
        })
    }
}

/// `graph_neighborhood` request (plan §8.1). Empty filter lists mean
/// "no filter". `at_ms: None` means live; otherwise the neighborhood is
/// reconstructed from temporal validity at that epoch-ms instant.
/// `depth: 0` and `limit: 0` select the documented defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNeighborhoodRequest {
    pub center_entity_id: String,
    #[serde(default = "default_graph_depth")]
    pub depth: u32,
    #[serde(default)]
    pub relationship_kinds: Vec<GraphRelationshipKind>,
    #[serde(default)]
    pub entity_kinds: Vec<GraphEntityKind>,
    #[serde(default)]
    pub at_ms: Option<i64>,
    #[serde(default)]
    pub limit: usize,
}

fn default_graph_depth() -> u32 {
    DEFAULT_GRAPH_DEPTH
}

impl Default for GraphNeighborhoodRequest {
    fn default() -> Self {
        Self {
            center_entity_id: String::new(),
            depth: DEFAULT_GRAPH_DEPTH,
            relationship_kinds: Vec::new(),
            entity_kinds: Vec::new(),
            at_ms: None,
            limit: 0,
        }
    }
}

impl GraphNeighborhoodRequest {
    /// Effective depth after defaulting; callers validate the maximum.
    pub fn effective_depth(&self) -> u32 {
        if self.depth == 0 {
            DEFAULT_GRAPH_DEPTH
        } else {
            self.depth
        }
    }
    /// Effective neighbor limit after defaulting and hard-capping.
    pub fn effective_limit(&self) -> usize {
        if self.limit == 0 {
            DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT
        } else {
            self.limit.min(MAX_GRAPH_NEIGHBORHOOD_LIMIT)
        }
    }
}

/// `graph_neighborhood` response (plan §8.1). `entities` excludes the
/// center. `counts` keys: `entities`, `relationships`,
/// `total_neighbors` (discovered before the limit), `returned_neighbors`,
/// `omitted_neighbors`, and `kind:<entity_kind>` per returned kind.
/// `truncated` is true exactly when `omitted_neighbors > 0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNeighborhood {
    pub center: GraphEntity,
    pub entities: Vec<GraphEntity>,
    pub relationships: Vec<GraphRelationship>,
    pub counts: BTreeMap<String, usize>,
    pub truncated: bool,
    pub generated_at: i64,
    pub depth: u32,
    pub at_ms: Option<i64>,
    pub limit: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kind_round_trips_cover_plan_list() {
        for kind in [
            "host",
            "process_instance",
            "executable",
            "thread",
            "module",
            "handle",
            "memory_region",
            "file",
            "registry_key",
            "service",
            "driver",
            "device",
            "network_interface",
            "socket",
            "connection",
            "network_flow",
            "dns_observation",
            "network_endpoint",
            "packet_observation",
            "resource",
            "event",
            "group",
        ] {
            let parsed = GraphEntityKind::parse(kind).unwrap_or_else(|| panic!("{kind}"));
            assert_eq!(parsed.as_str(), kind);
            assert_eq!(
                serde_json::to_value(parsed).unwrap(),
                Value::String(kind.into())
            );
        }
        assert!(GraphEntityKind::parse("nonsense").is_none());
        assert!(GraphRelationshipKind::parse("CONNECTS_TO").is_some());
        assert!(GraphRelationshipKind::parse("connects_to").is_none());
    }

    #[test]
    fn request_defaults_and_caps() {
        let request: GraphNeighborhoodRequest =
            serde_json::from_value(json!({"center_entity_id": "device"})).unwrap();
        assert_eq!(request.effective_depth(), DEFAULT_GRAPH_DEPTH);
        assert_eq!(request.effective_limit(), DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT);
        let big = GraphNeighborhoodRequest {
            limit: usize::MAX,
            ..Default::default()
        };
        assert_eq!(big.effective_limit(), MAX_GRAPH_NEIGHBORHOOD_LIMIT);
    }

    #[test]
    fn entity_conversion_promotes_typed_fields() {
        let entity = Entity::new("group:processes", entity_kinds::GROUP, "Processes")
            .with_attributes(json!({"group_kind": "processes", "member_count": 42}));
        let graph = GraphEntity::from_entity(&entity).unwrap();
        assert!(graph.is_group);
        assert_eq!(graph.member_count, Some(42));
        assert_eq!(graph.status, None);
    }
}
