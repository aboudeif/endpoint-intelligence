//! Investigation engine (SOURCE_OF_TRUTH §10.5, §10.6, §15.6, §15.7).
//!
//! An investigation is seeded by a process / connection / file / service /
//! event / time range / detection and automatically gathers related events
//! and relationships. Historical reconstruction rebuilds the topology as it
//! was at a timestamp from process lifetimes and connection first/last
//! seen. Replay walks the ordered event stream with a cursor.
//!
//! Limits are stated, not hidden: reconstruction is only as complete as
//! retained telemetry; a process whose exit was never observed is shown as
//! alive with that caveat in the report limitations.

use ei_common::{ConnectionRecord, EventEnvelope, ProcessInstance};
use ei_storage_sqlite::{EventFilter, EventStore, MAX_QUERY_LIMIT};
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum InvestigationError {
    #[error("storage error: {0}")]
    Storage(#[from] ei_storage_sqlite::StorageError),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid seed: {0}")]
    InvalidSeed(String),
}

pub type Result<T> = std::result::Result<T, InvestigationError>;

/// Tunables (§6: named, justified).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvestigationConfig {
    /// Default look-around window when a seed gives a point in time but no
    /// explicit range: ±30 minutes captures cause and effect for most
    /// interactive incidents without drowning the investigation.
    pub default_window_ms: i64,
    /// Cap on events gathered into one investigation (store page cap).
    pub max_events: usize,
    /// Cap on relationship edges derived for one investigation.
    pub max_relationships: usize,
}

impl Default for InvestigationConfig {
    fn default() -> Self {
        Self {
            default_window_ms: 30 * 60 * 1000,
            max_events: MAX_QUERY_LIMIT,
            max_relationships: 5_000,
        }
    }
}

/// What the investigation is seeded from (§10.5). At least one selector or
/// an explicit time range is required.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InvestigationSeed {
    pub title: Option<String>,
    pub entity_id: Option<String>,
    pub entity_type: Option<String>,
    pub process_instance_id: Option<String>,
    pub event_id: Option<String>,
    pub detection_id: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvestigationStatus {
    Open,
    InProgress,
    Closed,
}

/// A derived relationship between two entities, with its evidence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelationshipEdge {
    pub from_entity: String,
    pub to_entity: String,
    /// PARENT_OF | CONNECTS_TO | CORRELATED_WITH | OBSERVED_IN …
    pub kind: String,
    pub evidence_event_ids: Vec<String>,
    pub first_seen_ms: Option<i64>,
    pub last_seen_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Investigation {
    pub id: String,
    pub title: String,
    pub created_at_ms: i64,
    pub seed: InvestigationSeed,
    pub detection_id: Option<String>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub evidence_ids: Vec<String>,
    pub related_entities: Vec<String>,
    pub relationships: Vec<RelationshipEdge>,
    pub notes: Vec<String>,
    pub status: InvestigationStatus,
    pub limitations: Vec<String>,
}

fn event_matches_seed(event: &EventEnvelope, seed: &InvestigationSeed) -> bool {
    if let Some(id) = &seed.event_id {
        if &event.event_id == id {
            return true;
        }
    }
    if let Some(entity) = &seed.entity_id {
        if &event.entity_id == entity {
            return true;
        }
        // Payload references (file path, service name, destination…).
        if payload_contains(&event.payload, entity) {
            return true;
        }
    }
    if let Some(proc_id) = &seed.process_instance_id {
        if event.process_instance_id.as_deref() == Some(proc_id.as_str())
            || &event.entity_id == proc_id
        {
            return true;
        }
    }
    false
}

fn payload_contains(payload: &serde_json::Value, needle: &str) -> bool {
    match payload {
        serde_json::Value::String(s) => s == needle,
        serde_json::Value::Array(items) => items.iter().any(|v| payload_contains(v, needle)),
        serde_json::Value::Object(map) => map.values().any(|v| payload_contains(v, needle)),
        _ => false,
    }
}

/// Create an investigation from a seed, gathering related events and
/// relationships from the store, and persist it under the `investigations`
/// record kind. Related = same entity/process, payload reference, or shared
/// correlation id with a directly matching event, inside the time window.
pub fn create_from_seed(
    store: &EventStore,
    seed: InvestigationSeed,
    config: &InvestigationConfig,
) -> Result<Investigation> {
    if seed.entity_id.is_none()
        && seed.process_instance_id.is_none()
        && seed.event_id.is_none()
        && seed.detection_id.is_none()
        && seed.start_ms.is_none()
        && seed.end_ms.is_none()
    {
        return Err(InvestigationError::InvalidSeed(
            "seed needs an entity, process, event, detection, or time range".into(),
        ));
    }
    let now = ei_common::now_ms();
    // Resolve the seed event first so its timestamp/correlation can anchor
    // the window when no explicit range was given.
    let mut seed_event: Option<EventEnvelope> = None;
    if let Some(event_id) = &seed.event_id {
        let filter = EventFilter {
            limit: Some(config.max_events.min(MAX_QUERY_LIMIT)),
            ..Default::default()
        };
        // The store has no by-id event query; scan the bounded page. If the
        // event is older than the page, the investigation still proceeds on
        // the other selectors and says so in limitations.
        seed_event = store
            .query_events(&filter)?
            .into_iter()
            .find(|e| &e.event_id == event_id);
    }
    let anchor = seed_event.as_ref().map(|e| e.occurred_at).unwrap_or(now);
    let start_ms = seed
        .start_ms
        .unwrap_or_else(|| anchor - config.default_window_ms);
    let end_ms = seed
        .end_ms
        .unwrap_or_else(|| anchor + config.default_window_ms);
    if end_ms < start_ms {
        return Err(InvestigationError::InvalidSeed(
            "end_ms is before start_ms".into(),
        ));
    }

    let filter = EventFilter {
        since_ms: Some(start_ms),
        until_ms: Some(end_ms),
        limit: Some(config.max_events.min(MAX_QUERY_LIMIT)),
        ..Default::default()
    };
    let window_events = store.query_events(&filter)?;

    // Direct matches, then one correlation hop.
    let mut correlation_ids: Vec<String> = Vec::new();
    let mut related: Vec<EventEnvelope> = Vec::new();
    let time_range_only = seed.entity_id.is_none()
        && seed.process_instance_id.is_none()
        && seed.event_id.is_none()
        && seed.detection_id.is_none();
    for event in &window_events {
        if time_range_only || event_matches_seed(event, &seed) {
            if let Some(cid) = &event.correlation_id {
                if !correlation_ids.contains(cid) {
                    correlation_ids.push(cid.clone());
                }
            }
            related.push(event.clone());
        }
    }
    if !time_range_only && !correlation_ids.is_empty() {
        for event in &window_events {
            if related.iter().any(|e| e.event_id == event.event_id) {
                continue;
            }
            if let Some(cid) = &event.correlation_id {
                if correlation_ids.contains(cid) {
                    related.push(event.clone());
                }
            }
        }
    }
    related.sort_by_key(|e| e.occurred_at);

    let mut related_entities: Vec<String> = Vec::new();
    for event in &related {
        if !related_entities.contains(&event.entity_id) {
            related_entities.push(event.entity_id.clone());
        }
        if let Some(proc_id) = &event.process_instance_id {
            if !related_entities.contains(proc_id) {
                related_entities.push(proc_id.clone());
            }
        }
    }

    let relationships = derive_relationships(store, &related, config)?;
    let mut limitations = vec![
        "related events are limited to retained telemetry inside the window; \
         gaps in collection appear as absence, not as proof nothing happened"
            .to_string(),
    ];
    if seed.event_id.is_some() && seed_event.is_none() {
        limitations.push(
            "seed event was not found in the queried page; window anchored on other selectors"
                .to_string(),
        );
    }
    if related.len() >= config.max_events.min(MAX_QUERY_LIMIT) {
        limitations.push(format!(
            "event gathering hit the {}-event cap; narrow the window for completeness",
            config.max_events.min(MAX_QUERY_LIMIT)
        ));
    }

    let title = seed.title.clone().unwrap_or_else(|| {
        let subject = seed
            .entity_id
            .clone()
            .or_else(|| seed.process_instance_id.clone())
            .or_else(|| seed.event_id.clone())
            .or_else(|| seed.detection_id.clone())
            .unwrap_or_else(|| "time range".to_string());
        format!("Investigation: {subject}")
    });

    let investigation = Investigation {
        id: uuid::Uuid::new_v4().to_string(),
        title,
        created_at_ms: now,
        detection_id: seed.detection_id.clone(),
        seed,
        start_ms,
        end_ms,
        evidence_ids: related.iter().map(|e| e.event_id.clone()).collect(),
        related_entities,
        relationships,
        notes: Vec::new(),
        status: InvestigationStatus::Open,
        limitations,
    };
    store.put_record(
        "investigations",
        &investigation.id,
        &serde_json::to_value(&investigation)?,
    )?;
    Ok(investigation)
}

fn derive_relationships(
    store: &EventStore,
    events: &[EventEnvelope],
    config: &InvestigationConfig,
) -> Result<Vec<RelationshipEdge>> {
    let mut edges: Vec<RelationshipEdge> = Vec::new();
    let push_edge = |edges: &mut Vec<RelationshipEdge>, edge: RelationshipEdge| {
        if edges.len() >= config.max_relationships {
            return;
        }
        if let Some(existing) = edges.iter_mut().find(|e| {
            e.from_entity == edge.from_entity
                && e.to_entity == edge.to_entity
                && e.kind == edge.kind
        }) {
            for id in edge.evidence_event_ids {
                if !existing.evidence_event_ids.contains(&id) {
                    existing.evidence_event_ids.push(id);
                }
            }
            existing.first_seen_ms = match (existing.first_seen_ms, edge.first_seen_ms) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            existing.last_seen_ms = match (existing.last_seen_ms, edge.last_seen_ms) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
        } else {
            edges.push(edge);
        }
    };

    // Parent/child from process instances touched by the evidence.
    let processes = store.list_process_instances(false)?;
    let touched: Vec<&str> = events
        .iter()
        .filter_map(|e| e.process_instance_id.as_deref())
        .chain(events.iter().map(|e| e.entity_id.as_str()))
        .collect();
    for proc in &processes {
        if !touched.contains(&proc.instance_id.as_str()) {
            continue;
        }
        if let Some(parent) = &proc.parent_instance_id {
            push_edge(
                &mut edges,
                RelationshipEdge {
                    from_entity: parent.clone(),
                    to_entity: proc.instance_id.clone(),
                    kind: ei_common::relationship_kinds::PARENT_OF.to_string(),
                    evidence_event_ids: events
                        .iter()
                        .filter(|e| {
                            e.entity_id == proc.instance_id
                                || e.process_instance_id.as_deref()
                                    == Some(proc.instance_id.as_str())
                        })
                        .map(|e| e.event_id.clone())
                        .collect(),
                    first_seen_ms: Some(proc.started_at),
                    last_seen_ms: proc.exited_at,
                },
            );
        }
    }

    // Process -> remote endpoint from connections.
    let connections = store.list_connections(None)?;
    for conn in &connections {
        let Some(proc_id) = &conn.process_instance_id else {
            continue;
        };
        if !touched.contains(&proc_id.as_str()) {
            continue;
        }
        if let Some(remote) = &conn.remote_addr {
            let endpoint = match conn.remote_port {
                Some(port) => format!("{remote}:{port}"),
                None => remote.clone(),
            };
            push_edge(
                &mut edges,
                RelationshipEdge {
                    from_entity: proc_id.clone(),
                    to_entity: endpoint,
                    kind: ei_common::relationship_kinds::CONNECTS_TO.to_string(),
                    evidence_event_ids: events
                        .iter()
                        .filter(|e| e.process_instance_id.as_deref() == Some(proc_id.as_str()))
                        .map(|e| e.event_id.clone())
                        .collect(),
                    first_seen_ms: Some(conn.first_seen),
                    last_seen_ms: Some(conn.last_seen),
                },
            );
        }
    }

    // Correlation edges between distinct entities sharing a correlation id.
    let mut by_correlation: std::collections::BTreeMap<&str, Vec<&EventEnvelope>> =
        std::collections::BTreeMap::new();
    for event in events {
        if let Some(cid) = &event.correlation_id {
            by_correlation.entry(cid.as_str()).or_default().push(event);
        }
    }
    for group in by_correlation.values() {
        let mut entities: Vec<&str> = group.iter().map(|e| e.entity_id.as_str()).collect();
        entities.sort_unstable();
        entities.dedup();
        for pair in entities.windows(2) {
            push_edge(
                &mut edges,
                RelationshipEdge {
                    from_entity: pair[0].to_string(),
                    to_entity: pair[1].to_string(),
                    kind: ei_common::relationship_kinds::CORRELATED_WITH.to_string(),
                    evidence_event_ids: group.iter().map(|e| e.event_id.clone()).collect(),
                    first_seen_ms: group.iter().map(|e| e.occurred_at).min(),
                    last_seen_ms: group.iter().map(|e| e.occurred_at).max(),
                },
            );
        }
    }
    Ok(edges)
}

// ---------------------------------------------------------------------------
// Historical reconstruction (§15.6)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologyNode {
    pub entity_id: String,
    pub entity_type: String,
    pub label: String,
    pub attributes: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalTopology {
    pub at_ms: i64,
    pub nodes: Vec<TopologyNode>,
    pub edges: Vec<RelationshipEdge>,
    pub limitations: Vec<String>,
}

/// Rebuild the process/connection topology as it was at `timestamp_ms`:
/// processes alive then (started ≤ t ≤ exited, or no exit observed) and
/// connections whose first/last seen bracket t.
pub fn topology_at(store: &EventStore, timestamp_ms: i64) -> Result<HistoricalTopology> {
    let processes: Vec<ProcessInstance> = store
        .list_process_instances(false)?
        .into_iter()
        .filter(|p| p.was_alive_at(timestamp_ms))
        .collect();
    let connections: Vec<ConnectionRecord> = store
        .list_connections(None)?
        .into_iter()
        .filter(|c| c.first_seen <= timestamp_ms && timestamp_ms <= c.last_seen)
        .collect();

    let mut nodes: Vec<TopologyNode> = Vec::new();
    let mut edges: Vec<RelationshipEdge> = Vec::new();
    let alive_ids: Vec<&str> = processes.iter().map(|p| p.instance_id.as_str()).collect();
    for proc in &processes {
        nodes.push(TopologyNode {
            entity_id: proc.instance_id.clone(),
            entity_type: ei_common::entity_kinds::PROCESS_INSTANCE.to_string(),
            label: proc.name.clone(),
            attributes: serde_json::to_value(proc)?,
        });
        if let Some(parent) = &proc.parent_instance_id {
            if alive_ids.contains(&parent.as_str()) {
                edges.push(RelationshipEdge {
                    from_entity: parent.clone(),
                    to_entity: proc.instance_id.clone(),
                    kind: ei_common::relationship_kinds::PARENT_OF.to_string(),
                    evidence_event_ids: vec![],
                    first_seen_ms: Some(proc.started_at),
                    last_seen_ms: proc.exited_at,
                });
            }
        }
    }
    for conn in &connections {
        nodes.push(TopologyNode {
            entity_id: conn.id.clone(),
            entity_type: ei_common::entity_kinds::CONNECTION.to_string(),
            label: format!(
                "{} {}:{} -> {}:{}",
                conn.protocol,
                conn.local_addr,
                conn.local_port,
                conn.remote_addr.as_deref().unwrap_or("-"),
                conn.remote_port
                    .map(|p| p.to_string())
                    .unwrap_or_else(|| "-".into())
            ),
            attributes: serde_json::to_value(conn)?,
        });
        if let Some(proc_id) = &conn.process_instance_id {
            edges.push(RelationshipEdge {
                from_entity: proc_id.clone(),
                to_entity: conn.id.clone(),
                kind: ei_common::relationship_kinds::CONNECTS_TO.to_string(),
                evidence_event_ids: vec![],
                first_seen_ms: Some(conn.first_seen),
                last_seen_ms: Some(conn.last_seen),
            });
        }
    }

    Ok(HistoricalTopology {
        at_ms: timestamp_ms,
        nodes,
        edges,
        limitations: vec![
            "reconstruction uses retained process lifetimes and connection \
             first/last seen; a process whose exit was never observed is \
             shown as alive, and short-lived connections between polls may \
             be missing"
                .to_string(),
        ],
    })
}

// ---------------------------------------------------------------------------
// Replay (§15.6 playback)
// ---------------------------------------------------------------------------

/// Events in `[start_ms, end_ms]`, timeline-ordered.
pub fn events_between(
    store: &EventStore,
    start_ms: i64,
    end_ms: i64,
    limit: Option<usize>,
) -> Result<Vec<EventEnvelope>> {
    let filter = EventFilter {
        since_ms: Some(start_ms),
        until_ms: Some(end_ms),
        limit: Some(limit.unwrap_or(MAX_QUERY_LIMIT).min(MAX_QUERY_LIMIT)),
        ..Default::default()
    };
    let mut events = store.query_events(&filter)?;
    events.sort_by_key(|e| e.occurred_at);
    Ok(events)
}

/// Cursor over an ordered event stream for timeline playback.
#[derive(Debug, Clone)]
pub struct ReplaySession {
    events: Vec<EventEnvelope>,
    cursor: Option<usize>,
}

impl ReplaySession {
    pub fn new(mut events: Vec<EventEnvelope>) -> Self {
        events.sort_by_key(|e| e.occurred_at);
        Self {
            events,
            cursor: None,
        }
    }

    pub fn from_store(store: &EventStore, start_ms: i64, end_ms: i64) -> Result<Self> {
        Ok(Self::new(events_between(store, start_ms, end_ms, None)?))
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn current(&self) -> Option<&EventEnvelope> {
        self.cursor.and_then(|i| self.events.get(i))
    }

    pub fn position(&self) -> Option<usize> {
        self.cursor
    }

    /// Advance one event; `None` at the end (cursor stays on the last).
    pub fn next_event(&mut self) -> Option<&EventEnvelope> {
        let next = match self.cursor {
            None => 0,
            Some(i) => i + 1,
        };
        if next < self.events.len() {
            self.cursor = Some(next);
            self.current()
        } else {
            None
        }
    }

    /// Step back one event; `None` before the first.
    pub fn prev(&mut self) -> Option<&EventEnvelope> {
        match self.cursor {
            Some(0) | None => None,
            Some(i) => {
                self.cursor = Some(i - 1);
                self.current()
            }
        }
    }

    /// Seek to the first event at or after `timestamp_ms`.
    pub fn seek(&mut self, timestamp_ms: i64) -> Option<&EventEnvelope> {
        match self
            .events
            .iter()
            .position(|e| e.occurred_at >= timestamp_ms)
        {
            Some(i) => {
                self.cursor = Some(i);
                self.current()
            }
            None => None,
        }
    }

    /// All events at or before the cursor — the state replay has reached.
    pub fn events_up_to_cursor(&self) -> &[EventEnvelope] {
        match self.cursor {
            Some(i) => &self.events[..=i.min(self.events.len().saturating_sub(1))],
            None => &[],
        }
    }
}

// ---------------------------------------------------------------------------
// Export (§10.6 explainability)
// ---------------------------------------------------------------------------

pub fn export_json(investigation: &Investigation) -> Result<String> {
    Ok(serde_json::to_string_pretty(investigation)?)
}

/// Markdown report with evidence references and limitations. Evidence is
/// referenced by id so every claim can be traced back to stored events.
pub fn export_markdown(investigation: &Investigation, evidence: &[EventEnvelope]) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", investigation.title));
    out.push_str(&format!(
        "- Investigation id: `{}`\n- Created: {} (epoch ms)\n- Status: {:?}\n\
         - Window: {} .. {} (epoch ms)\n",
        investigation.id,
        investigation.created_at_ms,
        investigation.status,
        investigation.start_ms,
        investigation.end_ms
    ));
    if let Some(detection) = &investigation.detection_id {
        out.push_str(&format!("- Seeded from detection: `{detection}`\n"));
    }
    out.push_str("\n## Related entities\n\n");
    if investigation.related_entities.is_empty() {
        out.push_str("None found in retained telemetry for the window.\n");
    } else {
        for entity in &investigation.related_entities {
            out.push_str(&format!("- `{entity}`\n"));
        }
    }
    out.push_str("\n## Relationships\n\n");
    if investigation.relationships.is_empty() {
        out.push_str("No relationships derived.\n");
    } else {
        for edge in &investigation.relationships {
            out.push_str(&format!(
                "- `{}` -{}-> `{}` (evidence: {})\n",
                edge.from_entity,
                edge.kind,
                edge.to_entity,
                if edge.evidence_event_ids.is_empty() {
                    "topology state".to_string()
                } else {
                    edge.evidence_event_ids
                        .iter()
                        .map(|id| format!("`{id}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            ));
        }
    }
    out.push_str("\n## Evidence timeline\n\n");
    let mut sorted: Vec<&EventEnvelope> = evidence.iter().collect();
    sorted.sort_by_key(|e| e.occurred_at);
    if sorted.is_empty() {
        out.push_str("No evidence events in the window.\n");
    } else {
        for event in sorted {
            out.push_str(&format!(
                "- {} `{}` {} on `{}` (provider {}, attribution {:?}, confidence {:.2})\n",
                event.occurred_at,
                event.event_id,
                event.event_type,
                event.entity_id,
                event.provider,
                event.attribution,
                event.confidence
            ));
        }
    }
    if !investigation.notes.is_empty() {
        out.push_str("\n## Notes\n\n");
        for note in &investigation.notes {
            out.push_str(&format!("- {note}\n"));
        }
    }
    out.push_str("\n## Limitations\n\n");
    for limitation in &investigation.limitations {
        out.push_str(&format!("- {limitation}\n"));
    }
    out.push_str(
        "\nCorrelation in this report is not causation; alternative \
         explanations must be considered before acting (§10.6).\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with_data() -> EventStore {
        let store = EventStore::open_in_memory().unwrap();
        let mut parent = ProcessInstance::new("proc-parent", 100, "explorer.exe", 1_000);
        parent.path = Some("C:\\Windows\\explorer.exe".into());
        let mut child = ProcessInstance::new("proc-child", 200, "app.exe", 2_000);
        child.parent_instance_id = Some("proc-parent".into());
        child.exited_at = Some(9_000);
        store.upsert_process_instance(&parent).unwrap();
        store.upsert_process_instance(&child).unwrap();

        let mut conn = ConnectionRecord::new("conn-1", "tcp", "192.168.1.5", 50_000);
        conn.process_instance_id = Some("proc-child".into());
        conn.remote_addr = Some("203.0.113.10".into());
        conn.remote_port = Some(443);
        conn.first_seen = 3_000;
        conn.last_seen = 8_000;
        store.upsert_connection(&conn).unwrap();

        let mk = |id: &str, event_type: &str, at: i64, entity: &str| {
            let mut e = EventEnvelope::new(
                event_type,
                "test",
                "test",
                "host-1",
                "process_instance",
                entity,
                serde_json::json!({"path": "C:\\Apps\\app.exe"}),
            );
            e.event_id = id.to_string();
            e.occurred_at = at;
            e.observed_at = at;
            e.ingested_at = at;
            e.process_instance_id = Some(entity.to_string());
            e.correlation_id = Some("corr-1".to_string());
            e
        };
        store
            .insert_events(&[
                mk("ev1", "process.created", 2_000, "proc-child"),
                mk("ev2", "network.connection_opened", 3_000, "proc-child"),
                mk("ev3", "process.exited", 9_000, "proc-child"),
                mk("ev-other", "process.created", 2_500, "proc-unrelated"),
            ])
            .unwrap();
        store
    }

    #[test]
    fn create_from_seed_gathers_related_and_persists() {
        let store = store_with_data();
        let seed = InvestigationSeed {
            process_instance_id: Some("proc-child".into()),
            start_ms: Some(0),
            end_ms: Some(10_000),
            ..Default::default()
        };
        let inv = create_from_seed(&store, seed, &InvestigationConfig::default()).unwrap();
        assert!(inv.evidence_ids.contains(&"ev1".to_string()));
        assert!(inv.evidence_ids.contains(&"ev2".to_string()));
        // Correlation hop pulls in the unrelated entity sharing corr-1.
        assert!(inv.evidence_ids.contains(&"ev-other".to_string()));
        assert!(inv
            .relationships
            .iter()
            .any(|r| r.kind == "PARENT_OF" && r.to_entity == "proc-child"));
        assert!(inv.relationships.iter().any(|r| r.kind == "CONNECTS_TO"));
        assert!(!inv.limitations.is_empty());
        let stored = store.get_record("investigations", &inv.id).unwrap();
        assert!(stored.is_some());
    }

    #[test]
    fn empty_seed_is_rejected() {
        let store = store_with_data();
        assert!(create_from_seed(
            &store,
            InvestigationSeed::default(),
            &InvestigationConfig::default()
        )
        .is_err());
    }

    #[test]
    fn topology_at_reconstructs_history() {
        let store = store_with_data();
        let at_5000 = topology_at(&store, 5_000).unwrap();
        let ids: Vec<&str> = at_5000.nodes.iter().map(|n| n.entity_id.as_str()).collect();
        assert!(ids.contains(&"proc-parent"));
        assert!(ids.contains(&"proc-child"));
        assert!(ids.contains(&"conn-1"));
        assert!(at_5000.edges.iter().any(|e| e.kind == "PARENT_OF"));

        // After the child exited and the connection closed.
        let at_9500 = topology_at(&store, 9_500).unwrap();
        let ids: Vec<&str> = at_9500.nodes.iter().map(|n| n.entity_id.as_str()).collect();
        assert!(ids.contains(&"proc-parent"));
        assert!(!ids.contains(&"proc-child"));
        assert!(!ids.contains(&"conn-1"));
    }

    #[test]
    fn replay_cursor_moves_and_seeks() {
        let store = store_with_data();
        let mut replay = ReplaySession::from_store(&store, 0, 10_000).unwrap();
        assert_eq!(replay.len(), 4);
        assert_eq!(replay.next_event().unwrap().event_id, "ev1");
        assert_eq!(replay.next_event().unwrap().event_id, "ev-other");
        assert_eq!(replay.prev().unwrap().event_id, "ev1");
        assert_eq!(replay.seek(8_500).unwrap().event_id, "ev3");
        assert!(replay.next_event().is_none());
        assert_eq!(replay.events_up_to_cursor().len(), 4);
        assert!(replay.seek(999_999).is_none());
    }

    #[test]
    fn export_contains_evidence_and_limitations() {
        let store = store_with_data();
        let seed = InvestigationSeed {
            entity_id: Some("proc-child".into()),
            start_ms: Some(0),
            end_ms: Some(10_000),
            ..Default::default()
        };
        let inv = create_from_seed(&store, seed, &InvestigationConfig::default()).unwrap();
        let evidence = events_between(&store, 0, 10_000, None).unwrap();
        let md = export_markdown(&inv, &evidence);
        assert!(md.contains("ev1"));
        assert!(md.contains("## Limitations"));
        assert!(md.contains("not causation"));
        let json = export_json(&inv).unwrap();
        assert!(json.contains(&inv.id));
    }
}
