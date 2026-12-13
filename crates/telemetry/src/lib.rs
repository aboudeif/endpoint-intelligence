//! Collector contracts shared by every telemetry source (plan §6, §6.7).
//!
//! Collectors emit observations only; ingestion normalizes and entity
//! resolution owns identity (plan §7, module boundary rules). A collector
//! that cannot observe on the current platform returns
//! [`CollectorError::Unavailable`] — it never fabricates data.

use ei_common::{Attribution, CollectorHealth, EventEnvelope};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Envelope schema version emitted by collectors in this crate family.
/// Registered in `docs/CONTRACT_REGISTRY.md`; bump only with a contract change.
pub const EVENT_SCHEMA_VERSION: u32 = 1;

/// Confidence assigned to a directly observed fact from an OS API.
pub const CONFIDENCE_OBSERVED: f64 = 1.0;
/// Confidence assigned to a fact derived from a snapshot diff (the change is
/// real, but its exact instant between two polls is estimated).
pub const CONFIDENCE_SNAPSHOT_DIFF: f64 = 0.9;
/// Confidence assigned to an inference (e.g. "traffic to port 53 is DNS").
pub const CONFIDENCE_INFERRED: f64 = 0.6;

#[derive(Debug, thiserror::Error)]
pub enum CollectorError {
    /// The source does not exist on this platform / is not enabled.
    #[error("collector unavailable: {0}")]
    Unavailable(String),
    /// The source exists but the service identity may not read it.
    #[error("collector permission denied: {0}")]
    PermissionDenied(String),
    /// The source failed for another, described reason.
    #[error("collector failed: {0}")]
    Failed(String),
}

impl CollectorError {
    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable(reason.into())
    }
    pub fn failed(reason: impl Into<String>) -> Self {
        Self::Failed(reason.into())
    }
    /// Stable machine-readable category for health reporting / IPC.
    pub fn category(&self) -> &'static str {
        match self {
            Self::Unavailable(_) => "unavailable",
            Self::PermissionDenied(_) => "permission_denied",
            Self::Failed(_) => "failed",
        }
    }
}

pub type CollectorResult<T> = Result<T, CollectorError>;

/// Lifecycle state of one collector, as reported to health aggregation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectorState {
    /// Polling successfully.
    Healthy,
    /// Polling, but with loss or partial data (see message / lost counters).
    Degraded,
    /// Source absent on this platform or disabled by configuration.
    Unavailable,
    /// Source present but not readable by the service identity.
    PermissionDenied,
    /// Last poll failed.
    Failed,
    /// Configured off (e.g. packet capture, WFP observation by default).
    Disabled,
}

impl CollectorState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Unavailable => "unavailable",
            Self::PermissionDenied => "permission_denied",
            Self::Failed => "failed",
            Self::Disabled => "disabled",
        }
    }
}

/// Mutable health bookkeeping a collector updates as it polls. Converts into
/// the shared [`CollectorHealth`] record persisted by storage.
#[derive(Debug, Clone)]
pub struct HealthTracker {
    collector_id: String,
    state: CollectorState,
    message: Option<String>,
    last_poll_at: Option<i64>,
    events_emitted: u64,
    errors: u64,
    lost_events: u64,
}

impl HealthTracker {
    pub fn new(collector_id: impl Into<String>) -> Self {
        Self {
            collector_id: collector_id.into(),
            state: CollectorState::Unavailable,
            message: Some("not polled yet".to_string()),
            last_poll_at: None,
            events_emitted: 0,
            errors: 0,
            lost_events: 0,
        }
    }

    pub fn record_success(&mut self, now_ms: i64, emitted: usize) {
        self.state = if self.lost_events > 0 {
            CollectorState::Degraded
        } else {
            CollectorState::Healthy
        };
        self.message = None;
        self.last_poll_at = Some(now_ms);
        self.events_emitted += emitted as u64;
    }

    pub fn record_error(&mut self, now_ms: i64, err: &CollectorError) {
        self.state = match err {
            CollectorError::Unavailable(_) => CollectorState::Unavailable,
            CollectorError::PermissionDenied(_) => CollectorState::PermissionDenied,
            CollectorError::Failed(_) => CollectorState::Failed,
        };
        self.message = Some(err.to_string());
        self.last_poll_at = Some(now_ms);
        self.errors += 1;
    }

    pub fn record_disabled(&mut self, reason: impl Into<String>) {
        self.state = CollectorState::Disabled;
        self.message = Some(reason.into());
    }

    /// Record source-reported loss (ETW lost events/buffers, plan §6.1).
    /// Loss is cumulative and downgrades health; it is never hidden.
    pub fn record_lost(&mut self, lost_events: u64) {
        self.lost_events = self.lost_events.saturating_add(lost_events);
        if self.lost_events > 0 && self.state == CollectorState::Healthy {
            self.state = CollectorState::Degraded;
        }
    }

    pub fn snapshot(&self) -> CollectorHealth {
        CollectorHealth {
            collector_id: self.collector_id.clone(),
            status: self.state.as_str().to_string(),
            last_event_at: self.last_poll_at,
            events_total: self.events_emitted,
            events_lost: self.lost_events,
            message: self.message.clone(),
        }
    }
}

/// A telemetry source. Implementations are polled by the agent runtime on the
/// interval from configuration; push sources (ETW) buffer internally and
/// drain on poll so the runtime has one scheduling model.
pub trait Collector: Send {
    /// Stable source id, e.g. `"process.toolhelp"`. Used as `source_id`.
    fn id(&self) -> &'static str;
    /// Human/provider name recorded on every event, e.g. `"Toolhelp32"`.
    fn provider(&self) -> &'static str;
    fn health(&self) -> CollectorHealth;
    /// Collect everything observed since the last poll.
    fn poll(&mut self) -> CollectorResult<Vec<EventEnvelope>>;
}

/// Inputs for [`make_event`]; grouped so call sites name every attribution
/// decision instead of passing positional booleans (plan §6.7).
#[derive(Debug, Clone)]
pub struct EventDraft {
    pub event_type: String,
    pub occurred_at: i64,
    pub observed_at: i64,
    pub entity_type: String,
    pub entity_id: String,
    pub process_instance_id: Option<String>,
    pub attribution: Attribution,
    pub confidence: f64,
    pub is_estimated: bool,
    pub payload: Value,
    pub raw_evidence_reference: Option<String>,
}

impl EventDraft {
    pub fn new(
        event_type: impl Into<String>,
        occurred_at: i64,
        observed_at: i64,
        entity_type: impl Into<String>,
        entity_id: impl Into<String>,
        payload: Value,
    ) -> Self {
        Self {
            event_type: event_type.into(),
            occurred_at,
            observed_at,
            entity_type: entity_type.into(),
            entity_id: entity_id.into(),
            process_instance_id: None,
            attribution: Attribution::Exact,
            confidence: CONFIDENCE_OBSERVED,
            is_estimated: false,
            payload,
            raw_evidence_reference: None,
        }
    }
}

/// Build a fully attributed envelope (plan §7.1). `ingested_at` is stamped by
/// ingestion when the event enters the pipeline, so it starts equal to
/// `observed_at` here and is overwritten there; collectors never claim an
/// ingestion time they did not witness.
pub fn make_event(
    source_id: &str,
    provider: &str,
    host_id: &str,
    draft: EventDraft,
) -> EventEnvelope {
    EventEnvelope {
        schema_version: EVENT_SCHEMA_VERSION,
        event_id: uuid::Uuid::new_v4().to_string(),
        event_type: draft.event_type,
        occurred_at: draft.occurred_at,
        observed_at: draft.observed_at,
        ingested_at: draft.observed_at,
        source_id: source_id.to_string(),
        provider: provider.to_string(),
        host_id: host_id.to_string(),
        entity_type: draft.entity_type,
        entity_id: draft.entity_id,
        process_instance_id: draft.process_instance_id,
        correlation_id: None,
        causation_id: None,
        attribution: draft.attribution,
        confidence: draft.confidence.clamp(0.0, 1.0),
        is_estimated: draft.is_estimated,
        payload: draft.payload,
        raw_evidence_reference: draft.raw_evidence_reference,
    }
}

/// Current UTC time as epoch milliseconds (the storage timestamp unit).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Host identity for envelopes: the machine name when the OS exposes it,
/// otherwise an explicit `"unknown-host"` — never an invented identifier.
pub fn host_id() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "unknown-host".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn health_tracker_transitions() {
        let mut h = HealthTracker::new("test.collector");
        assert_eq!(h.snapshot().status, "unavailable");
        h.record_success(1_000, 3);
        let s = h.snapshot();
        assert_eq!(s.status, "healthy");
        assert_eq!(s.events_total, 3);
        assert_eq!(s.last_event_at, Some(1_000));
        h.record_lost(2);
        assert_eq!(h.snapshot().status, "degraded");
        h.record_error(2_000, &CollectorError::PermissionDenied("no".into()));
        let s = h.snapshot();
        assert_eq!(s.status, "permission_denied");
        assert!(s.message.is_some());
        assert_eq!(s.events_lost, 2);
    }

    #[test]
    fn make_event_attributes_and_clamps() {
        let mut draft = EventDraft::new(
            "process.created",
            100,
            110,
            "process",
            "pid:42",
            json!({"pid": 42}),
        );
        draft.confidence = 1.5;
        let ev = make_event("process.toolhelp", "Toolhelp32", "host-1", draft);
        assert_eq!(ev.schema_version, EVENT_SCHEMA_VERSION);
        assert_eq!(ev.confidence, 1.0);
        assert_eq!(ev.ingested_at, 110);
        assert!(!ev.event_id.is_empty());
        assert_eq!(ev.source_id, "process.toolhelp");
    }

    #[test]
    fn error_categories_are_stable() {
        assert_eq!(CollectorError::unavailable("x").category(), "unavailable");
        assert_eq!(
            CollectorError::PermissionDenied("x".into()).category(),
            "permission_denied"
        );
        assert_eq!(CollectorError::failed("x").category(), "failed");
    }
}
