//! Shared domain contracts for Endpoint Intelligence (plan §7, §8).
//!
//! Every other crate codes against the types in this module. Stringly-typed
//! fields (event types, entity kinds, relationship kinds, statuses) use the
//! named constants in the sub-modules below instead of literals scattered
//! across the codebase (Technical Requirements §6).

pub mod graph;
pub use graph::{
    graph_ids, group_kinds, GraphEntity, GraphEntityKind, GraphNeighborhood,
    GraphNeighborhoodRequest, GraphRelationship, GraphRelationshipKind, DEFAULT_GRAPH_DEPTH,
    DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT, DEVICE_CENTER_ALIAS, MAX_GRAPH_DEPTH,
    MAX_GRAPH_NEIGHBORHOOD_LIMIT,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

/// Current event-envelope schema version (plan §7.1). Bump only with a
/// migration/compat note in `contracts/events/event-envelope.schema.json`.
pub const SCHEMA_VERSION: u32 = 1;

/// Confidence assigned to a directly observed fact.
pub const CONFIDENCE_EXACT: f64 = 1.0;
/// Confidence assigned when attribution is inferred from corroborating data
/// (e.g. a single PID + time-overlap match). Deliberately below exact so the
/// UI can render it as inferred rather than observed (plan §2.4, §6.7).
pub const CONFIDENCE_INFERRED: f64 = 0.8;
/// Confidence when attribution could not be established.
pub const CONFIDENCE_UNKNOWN: f64 = 0.0;
/// Valid confidence range, inclusive.
pub const CONFIDENCE_MIN: f64 = 0.0;
pub const CONFIDENCE_MAX: f64 = 1.0;

/// Milliseconds per second, for epoch-ms arithmetic.
pub const MS_PER_SECOND: i64 = 1_000;
/// Milliseconds per day, for retention arithmetic.
pub const MS_PER_DAY: i64 = 86_400_000;

/// Current wall-clock time as epoch milliseconds (UTC). Returns 0 only if the
/// system clock is set before the Unix epoch, which callers treat as unknown.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// How confidently an event/connection is attributed to its entity (§6.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Attribution {
    /// Directly observed by the source (e.g. ETW process-create).
    Exact,
    /// Derived by correlation; must be labelled as inferred in the UI.
    Inferred,
    /// Could not be established; shown as Unknown, never guessed (§24).
    #[default]
    Unknown,
}

impl Attribution {
    pub fn as_str(&self) -> &'static str {
        match self {
            Attribution::Exact => "exact",
            Attribution::Inferred => "inferred",
            Attribution::Unknown => "unknown",
        }
    }
    pub fn parse(s: &str) -> Attribution {
        match s.trim().to_ascii_lowercase().as_str() {
            "exact" => Attribution::Exact,
            "inferred" => Attribution::Inferred,
            _ => Attribution::Unknown,
        }
    }
    /// Default confidence consistent with this attribution level.
    pub fn default_confidence(&self) -> f64 {
        match self {
            Attribution::Exact => CONFIDENCE_EXACT,
            Attribution::Inferred => CONFIDENCE_INFERRED,
            Attribution::Unknown => CONFIDENCE_UNKNOWN,
        }
    }
}

/// Well-known event types. Collectors may emit additional dotted types, but
/// must register shared ones here rather than inventing literals (§6).
pub mod event_types {
    pub const PROCESS_CREATED: &str = "process.created";
    pub const PROCESS_EXITED: &str = "process.exited";
    pub const PROCESS_SNAPSHOT: &str = "process.snapshot";
    pub const CONNECTION_OPENED: &str = "network.connection_opened";
    pub const CONNECTION_CLOSED: &str = "network.connection_closed";
    pub const CONNECTION_SNAPSHOT: &str = "network.connection_snapshot";
    pub const DNS_QUERY: &str = "network.dns_query";
    pub const FILE_CREATED: &str = "file.created";
    pub const FILE_MODIFIED: &str = "file.modified";
    pub const FILE_DELETED: &str = "file.deleted";
    pub const FILE_RENAMED: &str = "file.renamed";
    pub const FILE_METADATA_CHANGED: &str = "file.metadata_changed";
    pub const FILE_INVENTORIED: &str = "file.inventoried";
    pub const REGISTRY_MODIFIED: &str = "registry.modified";
    pub const SERVICE_STATE_CHANGED: &str = "service.state_changed";
    pub const RESOURCE_SAMPLE: &str = "resource.sample";
    pub const TELEMETRY_GAP: &str = "telemetry.gap";
    pub const COLLECTOR_HEALTH: &str = "collector.health";
    pub const DETECTION_RAISED: &str = "detection.raised";
    pub const SYSTEM_EVENT: &str = "system.event";
}

/// Core entity kinds (plan §8.1).
pub mod entity_kinds {
    pub const HOST: &str = "host";
    pub const PROCESS_INSTANCE: &str = "process_instance";
    pub const EXECUTABLE: &str = "executable";
    pub const THREAD: &str = "thread";
    pub const MODULE: &str = "module";
    pub const HANDLE: &str = "handle";
    pub const MEMORY_REGION: &str = "memory_region";
    pub const FILE: &str = "file";
    pub const REGISTRY_KEY: &str = "registry_key";
    pub const SERVICE: &str = "service";
    pub const DRIVER: &str = "driver";
    pub const DEVICE: &str = "device";
    pub const NETWORK_INTERFACE: &str = "network_interface";
    pub const SOCKET: &str = "socket";
    pub const CONNECTION: &str = "connection";
    pub const NETWORK_FLOW: &str = "network_flow";
    pub const NETWORK_ENDPOINT: &str = "network_endpoint";
    pub const DNS_OBSERVATION: &str = "dns_observation";
    pub const PACKET_OBSERVATION: &str = "packet_observation";
    pub const RESOURCE: &str = "resource";
    pub const GROUP: &str = "group";
    pub const EVENT: &str = "event";
    pub const DETECTION: &str = "detection";
    pub const INVESTIGATION: &str = "investigation";
    pub const POLICY: &str = "policy";
    pub const EVIDENCE: &str = "evidence";
    pub const COLLECTOR: &str = "collector";
}

/// Core relationship kinds (plan §8.2).
pub mod relationship_kinds {
    pub const CREATED_BY: &str = "CREATED_BY";
    pub const PARENT_OF: &str = "PARENT_OF";
    pub const CHILD_OF: &str = "CHILD_OF";
    pub const RUNS_AS: &str = "RUNS_AS";
    pub const LOADS_MODULE: &str = "LOADS_MODULE";
    pub const OWNS_HANDLE: &str = "OWNS_HANDLE";
    pub const READS_FILE: &str = "READS_FILE";
    pub const WRITES_FILE: &str = "WRITES_FILE";
    pub const MODIFIES_REGISTRY: &str = "MODIFIES_REGISTRY";
    pub const BINDS_SOCKET: &str = "BINDS_SOCKET";
    pub const LISTENS_ON: &str = "LISTENS_ON";
    pub const CONNECTS_TO: &str = "CONNECTS_TO";
    pub const SENDS_TO: &str = "SENDS_TO";
    pub const RECEIVES_FROM: &str = "RECEIVES_FROM";
    pub const USES_SERVICE: &str = "USES_SERVICE";
    pub const DEPENDS_ON: &str = "DEPENDS_ON";
    pub const CONSUMES_RESOURCE: &str = "CONSUMES_RESOURCE";
    pub const OBSERVED_IN: &str = "OBSERVED_IN";
    pub const CORRELATED_WITH: &str = "CORRELATED_WITH";
    /// Derived UI grouping only (device/group/process -> group/member).
    /// Never an observed operating-system relationship.
    pub const CONTAINS: &str = "CONTAINS";
    /// Process instance hosting a service/driver, PID-supported only.
    pub const HOSTS_SERVICE: &str = "HOSTS_SERVICE";
}

/// Process lifecycle statuses.
pub mod process_status {
    pub const RUNNING: &str = "running";
    pub const EXITED: &str = "exited";
    pub const UNKNOWN: &str = "unknown";
}

/// Collector health statuses.
pub mod collector_status {
    pub const HEALTHY: &str = "healthy";
    pub const DEGRADED: &str = "degraded";
    pub const STOPPED: &str = "stopped";
    pub const ERROR: &str = "error";
    pub const DISABLED: &str = "disabled";
    pub const UNKNOWN: &str = "unknown";
}

/// Attribution methods recorded on relationships (plan §8.4).
pub mod attribution_methods {
    pub const OBSERVED: &str = "observed";
    pub const PID_TIME_OVERLAP: &str = "pid_time_overlap";
    pub const SNAPSHOT: &str = "snapshot";
    pub const CORRELATION: &str = "correlation";
    pub const DERIVED_GROUPING: &str = "derived_grouping";
    pub const PID_MATCH: &str = "pid_match";
    pub const UNKNOWN: &str = "unknown";
}

/// Unified event envelope (plan §7.1). All timestamps are epoch milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub schema_version: u32,
    pub event_id: String,
    pub event_type: String,
    pub occurred_at: i64,
    pub observed_at: i64,
    pub ingested_at: i64,
    pub source_id: String,
    pub provider: String,
    pub host_id: String,
    pub entity_type: String,
    pub entity_id: String,
    pub process_instance_id: Option<String>,
    pub correlation_id: Option<String>,
    pub causation_id: Option<String>,
    pub attribution: Attribution,
    pub confidence: f64,
    pub is_estimated: bool,
    pub payload: Value,
    pub raw_evidence_reference: Option<String>,
}

impl EventEnvelope {
    /// Creates an envelope with a fresh UUID event id and all three
    /// timestamps set to now. Collectors that know the true occurrence time
    /// should call [`EventEnvelope::with_occurred_at`] afterwards.
    pub fn new(
        event_type: impl Into<String>,
        source_id: impl Into<String>,
        provider: impl Into<String>,
        host_id: impl Into<String>,
        entity_type: impl Into<String>,
        entity_id: impl Into<String>,
        payload: Value,
    ) -> Self {
        let now = now_ms();
        Self {
            schema_version: SCHEMA_VERSION,
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: event_type.into(),
            occurred_at: now,
            observed_at: now,
            ingested_at: now,
            source_id: source_id.into(),
            provider: provider.into(),
            host_id: host_id.into(),
            entity_type: entity_type.into(),
            entity_id: entity_id.into(),
            process_instance_id: None,
            correlation_id: None,
            causation_id: None,
            attribution: Attribution::Exact,
            confidence: CONFIDENCE_EXACT,
            is_estimated: false,
            payload,
            raw_evidence_reference: None,
        }
    }

    pub fn with_occurred_at(mut self, occurred_at: i64) -> Self {
        self.occurred_at = occurred_at;
        self
    }
    pub fn with_observed_at(mut self, observed_at: i64) -> Self {
        self.observed_at = observed_at;
        self
    }
    pub fn with_process_instance_id(mut self, id: impl Into<String>) -> Self {
        self.process_instance_id = Some(id.into());
        self
    }
    pub fn with_correlation_id(mut self, id: impl Into<String>) -> Self {
        self.correlation_id = Some(id.into());
        self
    }
    pub fn with_causation_id(mut self, id: impl Into<String>) -> Self {
        self.causation_id = Some(id.into());
        self
    }
    pub fn with_attribution(mut self, attribution: Attribution, confidence: f64) -> Self {
        self.attribution = attribution;
        self.confidence = confidence;
        self
    }
    pub fn with_estimated(mut self, is_estimated: bool) -> Self {
        self.is_estimated = is_estimated;
        self
    }
    pub fn with_raw_evidence_reference(mut self, reference: impl Into<String>) -> Self {
        self.raw_evidence_reference = Some(reference.into());
        self
    }
}

/// A graph node (plan §8.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub attributes: Value,
}

impl Entity {
    pub fn new(id: impl Into<String>, kind: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
            label: label.into(),
            attributes: Value::Object(Default::default()),
        }
    }
    pub fn with_attributes(mut self, attributes: Value) -> Self {
        self.attributes = attributes;
        self
    }
}

/// A temporal graph edge (plan §8.2, §8.4). `valid_from`/`valid_to` bound the
/// interval in which the relationship held, enabling topology reconstruction
/// at a past timestamp; `None` means unbounded on that side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: String,
    pub from: String,
    pub to: String,
    pub kind: String,
    pub valid_from: Option<i64>,
    pub valid_to: Option<i64>,
    pub observed_at: i64,
    pub source_event_id: Option<String>,
    pub confidence: f64,
    pub attribution_method: String,
}

impl Relationship {
    pub fn new(from: impl Into<String>, to: impl Into<String>, kind: impl Into<String>) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            from: from.into(),
            to: to.into(),
            kind: kind.into(),
            valid_from: None,
            valid_to: None,
            observed_at: now_ms(),
            source_event_id: None,
            confidence: CONFIDENCE_EXACT,
            attribution_method: attribution_methods::OBSERVED.to_string(),
        }
    }
    /// True when the relationship was valid at `timestamp_ms`.
    pub fn is_valid_at(&self, timestamp_ms: i64) -> bool {
        self.valid_from.is_none_or(|from| timestamp_ms >= from)
            && self.valid_to.is_none_or(|to| timestamp_ms <= to)
    }
}

/// One process lifetime, PID-reuse safe: identity is `instance_id`, never the
/// PID alone (plan §8.3, §24).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessInstance {
    pub instance_id: String,
    pub pid: u32,
    pub parent_instance_id: Option<String>,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub path: Option<String>,
    pub command_line: Option<String>,
    pub user: Option<String>,
    pub session_id: Option<u32>,
    pub integrity: Option<String>,
    pub architecture: Option<String>,
    pub image_hash: Option<String>,
    pub signer: Option<String>,
    pub started_at: i64,
    pub exited_at: Option<i64>,
    pub exit_status: Option<i64>,
    pub cpu_percent: f64,
    pub memory_bytes: u64,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub thread_count: u32,
    pub status: String,
}

impl ProcessInstance {
    pub fn new(
        instance_id: impl Into<String>,
        pid: u32,
        name: impl Into<String>,
        started_at: i64,
    ) -> Self {
        Self {
            instance_id: instance_id.into(),
            pid,
            parent_instance_id: None,
            parent_pid: None,
            name: name.into(),
            path: None,
            command_line: None,
            user: None,
            session_id: None,
            integrity: None,
            architecture: None,
            image_hash: None,
            signer: None,
            started_at,
            exited_at: None,
            exit_status: None,
            cpu_percent: 0.0,
            memory_bytes: 0,
            disk_read_bps: 0,
            disk_write_bps: 0,
            net_rx_bps: 0,
            net_tx_bps: 0,
            thread_count: 0,
            status: process_status::RUNNING.to_string(),
        }
    }
    pub fn is_active(&self) -> bool {
        self.exited_at.is_none() && self.status != process_status::EXITED
    }
    /// True when this instance was alive at `timestamp_ms`.
    pub fn was_alive_at(&self, timestamp_ms: i64) -> bool {
        timestamp_ms >= self.started_at
            && self.exited_at.is_none_or(|exited| timestamp_ms <= exited)
    }
}

/// A network connection/socket observation attributed to a process instance
/// where the source allows it (plan §5.8, §5.9, §24).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectionRecord {
    pub id: String,
    pub process_instance_id: Option<String>,
    pub pid: Option<u32>,
    pub protocol: String,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: Option<String>,
    pub remote_port: Option<u16>,
    pub state: String,
    pub bytes_sent: u64,
    pub bytes_received: u64,
    pub first_seen: i64,
    pub last_seen: i64,
    pub attribution: Attribution,
}

impl ConnectionRecord {
    pub fn new(
        id: impl Into<String>,
        protocol: impl Into<String>,
        local_addr: impl Into<String>,
        local_port: u16,
    ) -> Self {
        let now = now_ms();
        Self {
            id: id.into(),
            process_instance_id: None,
            pid: None,
            protocol: protocol.into(),
            local_addr: local_addr.into(),
            local_port,
            remote_addr: None,
            remote_port: None,
            state: "unknown".to_string(),
            bytes_sent: 0,
            bytes_received: 0,
            first_seen: now,
            last_seen: now,
            attribution: Attribution::Unknown,
        }
    }
}

/// Collector liveness/loss reporting (plan §7.3, §7.4). Event loss is always
/// measured and surfaced, never hidden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectorHealth {
    pub collector_id: String,
    pub status: String,
    pub last_event_at: Option<i64>,
    pub events_total: u64,
    pub events_lost: u64,
    pub message: Option<String>,
}

impl CollectorHealth {
    pub fn new(collector_id: impl Into<String>, status: impl Into<String>) -> Self {
        Self {
            collector_id: collector_id.into(),
            status: status.into(),
            last_event_at: None,
            events_total: 0,
            events_lost: 0,
            message: None,
        }
    }
}

/// Identity of the monitored host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostInfo {
    pub host_id: String,
    pub hostname: String,
    pub os_version: Option<String>,
}

impl HostInfo {
    pub fn new(host_id: impl Into<String>, hostname: impl Into<String>) -> Self {
        Self {
            host_id: host_id.into(),
            hostname: hostname.into(),
            os_version: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelope_constructor_fills_ids_and_timestamps() {
        let e = EventEnvelope::new(
            event_types::PROCESS_CREATED,
            "etw",
            "kernel",
            "host-1",
            entity_kinds::PROCESS_INSTANCE,
            "proc-1",
            json!({"pid": 42}),
        );
        assert_eq!(e.schema_version, SCHEMA_VERSION);
        assert!(!e.event_id.is_empty());
        assert!(
            e.occurred_at > 0 && e.occurred_at == e.observed_at && e.observed_at == e.ingested_at
        );
        assert_eq!(e.attribution, Attribution::Exact);
        let other = EventEnvelope::new(
            event_types::PROCESS_CREATED,
            "etw",
            "kernel",
            "host-1",
            entity_kinds::PROCESS_INSTANCE,
            "proc-1",
            json!({}),
        );
        assert_ne!(e.event_id, other.event_id);
    }

    #[test]
    fn envelope_serde_round_trip_and_attribution_casing() {
        let e = EventEnvelope::new("x.y", "s", "p", "h", "process_instance", "i", json!({}))
            .with_attribution(Attribution::Inferred, CONFIDENCE_INFERRED)
            .with_process_instance_id("proc-1");
        let text = serde_json::to_string(&e).unwrap();
        assert!(text.contains("\"inferred\""));
        let back: EventEnvelope = serde_json::from_str(&text).unwrap();
        assert_eq!(e, back);
    }

    #[test]
    fn relationship_validity_window() {
        let mut r = Relationship::new("a", "b", relationship_kinds::PARENT_OF);
        r.valid_from = Some(100);
        r.valid_to = Some(200);
        assert!(!r.is_valid_at(99));
        assert!(r.is_valid_at(100));
        assert!(r.is_valid_at(200));
        assert!(!r.is_valid_at(201));
    }

    #[test]
    fn process_alive_window() {
        let mut p = ProcessInstance::new("proc-1", 10, "app.exe", 100);
        assert!(p.is_active() && p.was_alive_at(150) && !p.was_alive_at(50));
        p.exited_at = Some(200);
        p.status = process_status::EXITED.to_string();
        assert!(!p.is_active() && p.was_alive_at(200) && !p.was_alive_at(201));
    }
}
