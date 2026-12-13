//! Normalization & validation stage of the event pipeline (plan §7.2):
//! Collector -> **Normalization -> Validation -> Deduplication** -> ...
//!
//! Normalization is lossless with respect to meaning: it canonicalizes
//! casing/whitespace so downstream dedup, storage indexes and UI filters see
//! one spelling per concept. Validation never silently repairs data —
//! problems are reported as issues; only callers decide to drop (§22: no
//! hiding errors behind empty results).

use ei_common::{Attribution, EventEnvelope, CONFIDENCE_MAX, CONFIDENCE_MIN, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Clock-skew allowance before timestamp ordering becomes a warning. ETW and
/// snapshot collectors observe events slightly after they occur; 5 s absorbs
/// provider buffering without masking genuinely broken clocks.
pub const TIMESTAMP_SKEW_TOLERANCE_MS: i64 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueSeverity {
    /// Event must not be stored as-is.
    Error,
    /// Event is storable but suspicious; surfaced to the user (§7.4 spirit).
    Warning,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationIssue {
    pub severity: IssueSeverity,
    pub code: String,
    pub message: String,
}

impl ValidationIssue {
    fn error(code: &str, message: impl Into<String>) -> Self {
        Self {
            severity: IssueSeverity::Error,
            code: code.to_string(),
            message: message.into(),
        }
    }
    fn warning(code: &str, message: impl Into<String>) -> Self {
        Self {
            severity: IssueSeverity::Warning,
            code: code.to_string(),
            message: message.into(),
        }
    }
}

/// Issue codes (stable strings for tests/UI; §6 named constants).
pub mod issue_codes {
    pub const EMPTY_EVENT_ID: &str = "empty_event_id";
    pub const EMPTY_EVENT_TYPE: &str = "empty_event_type";
    pub const EMPTY_SOURCE_ID: &str = "empty_source_id";
    pub const EMPTY_ENTITY_ID: &str = "empty_entity_id";
    pub const UNSUPPORTED_SCHEMA_VERSION: &str = "unsupported_schema_version";
    pub const CONFIDENCE_OUT_OF_RANGE: &str = "confidence_out_of_range";
    pub const NEGATIVE_TIMESTAMP: &str = "negative_timestamp";
    pub const OBSERVED_BEFORE_OCCURRED: &str = "observed_before_occurred";
    pub const INGESTED_BEFORE_OBSERVED: &str = "ingested_before_observed";
    pub const ATTRIBUTION_CONFIDENCE_MISMATCH: &str = "attribution_confidence_mismatch";
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub issues: Vec<ValidationIssue>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        !self
            .issues
            .iter()
            .any(|i| i.severity == IssueSeverity::Error)
    }
    pub fn errors(&self) -> Vec<&ValidationIssue> {
        self.issues
            .iter()
            .filter(|i| i.severity == IssueSeverity::Error)
            .collect()
    }
    pub fn warnings(&self) -> Vec<&ValidationIssue> {
        self.issues
            .iter()
            .filter(|i| i.severity == IssueSeverity::Warning)
            .collect()
    }
}

#[derive(Debug, Error)]
#[error("event validation failed: {0}")]
pub struct ValidationError(pub String);

/// Validates an envelope, collecting every issue rather than failing fast.
pub fn validate(event: &EventEnvelope) -> ValidationReport {
    let mut issues = Vec::new();
    if event.event_id.trim().is_empty() {
        issues.push(ValidationIssue::error(
            issue_codes::EMPTY_EVENT_ID,
            "event_id is empty",
        ));
    }
    if event.event_type.trim().is_empty() {
        issues.push(ValidationIssue::error(
            issue_codes::EMPTY_EVENT_TYPE,
            "event_type is empty",
        ));
    }
    if event.source_id.trim().is_empty() {
        issues.push(ValidationIssue::error(
            issue_codes::EMPTY_SOURCE_ID,
            "source_id is empty",
        ));
    }
    if event.entity_id.trim().is_empty() {
        issues.push(ValidationIssue::error(
            issue_codes::EMPTY_ENTITY_ID,
            "entity_id is empty",
        ));
    }
    if event.schema_version == 0 || event.schema_version > SCHEMA_VERSION {
        issues.push(ValidationIssue::error(
            issue_codes::UNSUPPORTED_SCHEMA_VERSION,
            format!(
                "schema_version {} not supported (current {SCHEMA_VERSION})",
                event.schema_version
            ),
        ));
    }
    if !event.confidence.is_finite()
        || event.confidence < CONFIDENCE_MIN
        || event.confidence > CONFIDENCE_MAX
    {
        issues.push(ValidationIssue::error(
            issue_codes::CONFIDENCE_OUT_OF_RANGE,
            format!(
                "confidence {} outside [{CONFIDENCE_MIN}, {CONFIDENCE_MAX}]",
                event.confidence
            ),
        ));
    }
    for (name, ts) in [
        ("occurred_at", event.occurred_at),
        ("observed_at", event.observed_at),
        ("ingested_at", event.ingested_at),
    ] {
        if ts < 0 {
            issues.push(ValidationIssue::error(
                issue_codes::NEGATIVE_TIMESTAMP,
                format!("{name} is negative ({ts})"),
            ));
        }
    }
    // Ordering problems are warnings: provider clocks/buffering can produce
    // them legitimately, but the timeline must not present them as exact.
    if event.observed_at + TIMESTAMP_SKEW_TOLERANCE_MS < event.occurred_at {
        issues.push(ValidationIssue::warning(
            issue_codes::OBSERVED_BEFORE_OCCURRED,
            "observed_at is before occurred_at beyond skew tolerance",
        ));
    }
    if event.ingested_at + TIMESTAMP_SKEW_TOLERANCE_MS < event.observed_at {
        issues.push(ValidationIssue::warning(
            issue_codes::INGESTED_BEFORE_OBSERVED,
            "ingested_at is before observed_at beyond skew tolerance",
        ));
    }
    if event.attribution == Attribution::Exact && event.confidence < 1.0 {
        issues.push(ValidationIssue::warning(
            issue_codes::ATTRIBUTION_CONFIDENCE_MISMATCH,
            "exact attribution with confidence below 1.0",
        ));
    }
    if event.attribution == Attribution::Unknown && event.confidence > 0.5 {
        issues.push(ValidationIssue::warning(
            issue_codes::ATTRIBUTION_CONFIDENCE_MISMATCH,
            "unknown attribution with high confidence",
        ));
    }
    ValidationReport { issues }
}

/// Strict variant for pipeline gates: Err listing all error-severity issues.
pub fn validate_strict(event: &EventEnvelope) -> Result<ValidationReport, ValidationError> {
    let report = validate(event);
    if report.is_valid() {
        Ok(report)
    } else {
        let codes: Vec<&str> = report.errors().iter().map(|i| i.code.as_str()).collect();
        Err(ValidationError(codes.join(", ")))
    }
}

/// Canonical event-type spelling: trimmed, lower-case, spaces/hyphens become
/// underscores; dots (namespace separator) are preserved.
pub fn normalize_event_type(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c == ' ' || c == '-' { '_' } else { c })
        .collect()
}

/// Returns a normalized copy: canonical event_type/entity_type/provider
/// casing and trimmed identifiers. Payload and timestamps are untouched.
pub fn normalize(event: &EventEnvelope) -> EventEnvelope {
    let mut out = event.clone();
    out.event_type = normalize_event_type(&event.event_type);
    out.entity_type = event.entity_type.trim().to_ascii_lowercase();
    out.provider = event.provider.trim().to_string();
    out.source_id = event.source_id.trim().to_string();
    out.host_id = event.host_id.trim().to_string();
    out.entity_id = event.entity_id.trim().to_string();
    out.event_id = event.event_id.trim().to_string();
    out
}

/// Stable deduplication key for at-least-once delivery (plan §7.3): two
/// deliveries of the same observation — even with different event_id /
/// ingested_at — produce the same key. SHA-256 over the identifying fields
/// plus the canonical payload JSON.
pub fn dedup_key(event: &EventEnvelope) -> String {
    let normalized = normalize(event);
    let mut hasher = Sha256::new();
    for part in [
        normalized.source_id.as_str(),
        normalized.provider.as_str(),
        normalized.host_id.as_str(),
        normalized.event_type.as_str(),
        normalized.entity_type.as_str(),
        normalized.entity_id.as_str(),
        normalized.process_instance_id.as_deref().unwrap_or(""),
    ] {
        hasher.update(part.as_bytes());
        hasher.update(b"\x1f"); // unit separator: prevents field-boundary collisions
    }
    hasher.update(normalized.occurred_at.to_le_bytes());
    hasher.update(
        serde_json::to_string(&normalized.payload)
            .unwrap_or_default()
            .as_bytes(),
    );
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ei_common::{entity_kinds, event_types};
    use serde_json::json;

    fn sample() -> EventEnvelope {
        EventEnvelope::new(
            event_types::PROCESS_CREATED,
            "etw",
            "kernel",
            "host-1",
            entity_kinds::PROCESS_INSTANCE,
            "proc-1",
            json!({"pid": 7}),
        )
    }

    #[test]
    fn valid_event_passes() {
        let report = validate(&sample());
        assert!(report.is_valid(), "{:?}", report.issues);
        assert!(validate_strict(&sample()).is_ok());
    }

    #[test]
    fn confidence_out_of_range_is_error() {
        let mut e = sample();
        e.confidence = 1.5;
        let report = validate(&e);
        assert!(!report.is_valid());
        assert_eq!(
            report.errors()[0].code,
            issue_codes::CONFIDENCE_OUT_OF_RANGE
        );
        e.confidence = f64::NAN;
        assert!(!validate(&e).is_valid());
    }

    #[test]
    fn timestamp_disorder_is_warning_not_error() {
        let mut e = sample();
        e.occurred_at = e.observed_at + TIMESTAMP_SKEW_TOLERANCE_MS + 60_000;
        let report = validate(&e);
        assert!(report.is_valid());
        assert_eq!(
            report.warnings()[0].code,
            issue_codes::OBSERVED_BEFORE_OCCURRED
        );
    }

    #[test]
    fn normalize_canonicalizes_casing() {
        let mut e = sample();
        e.event_type = " Process-Created ".into();
        e.entity_type = "Process_Instance".into();
        let n = normalize(&e);
        assert_eq!(n.event_type, "process_created");
        assert_eq!(n.entity_type, "process_instance");
        assert_eq!(
            normalize_event_type("Network.DNS Query"),
            "network.dns_query"
        );
    }

    #[test]
    fn dedup_key_ignores_delivery_fields_but_not_content() {
        let a = sample();
        let mut b = a.clone();
        b.event_id = "different-id".into();
        b.ingested_at += 10_000;
        b.event_type = "PROCESS.CREATED".into();
        assert_eq!(dedup_key(&a), dedup_key(&b));
        let mut c = a.clone();
        c.payload = json!({"pid": 8});
        assert_ne!(dedup_key(&a), dedup_key(&c));
        let mut d = a.clone();
        d.occurred_at += 1;
        assert_ne!(dedup_key(&a), dedup_key(&d));
    }
}
