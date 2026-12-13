//! Correlation engine (plan §10.2): groups related events and links
//! connections to process instances with honest attribution downgrades.
//!
//! A temporal correlation is never presented as causation (§4.5): groups
//! carry their basis, and ambiguous links are reported as unknown instead
//! of guessed (§24).

use ei_common::{
    Attribution, ConnectionRecord, EventEnvelope, ProcessInstance, CONFIDENCE_EXACT,
    CONFIDENCE_INFERRED, CONFIDENCE_UNKNOWN,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Default time-window bucket for events with neither correlation nor
/// process identity: one minute groups a burst of related system activity
/// without merging unrelated hours into one story.
pub const DEFAULT_CORRELATION_WINDOW_MS: i64 = 60_000;
/// Confidence for an ambiguous (multi-candidate) link: present as a lead,
/// clearly below inferred, and never attached to a specific process.
pub const CONFIDENCE_AMBIGUOUS: f64 = 0.3;

/// Why events were grouped together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrelationBasis {
    CorrelationId,
    ProcessInstance,
    TimeWindow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorrelationGroup {
    pub correlation_id: Option<String>,
    pub process_instance_id: Option<String>,
    pub basis: CorrelationBasis,
    pub event_ids: Vec<String>,
    pub event_types: Vec<String>,
    pub started_at: i64,
    pub ended_at: i64,
}

/// Groups events by correlation_id first, then process instance, then
/// fixed time windows. Groups are returned in chronological order; event
/// ids inside a group are in occurrence order.
pub fn correlate(events: &[EventEnvelope]) -> Vec<CorrelationGroup> {
    correlate_with_window(events, DEFAULT_CORRELATION_WINDOW_MS)
}

pub fn correlate_with_window(events: &[EventEnvelope], window_ms: i64) -> Vec<CorrelationGroup> {
    let window_ms = window_ms.max(1);
    let mut sorted: Vec<&EventEnvelope> = events.iter().collect();
    sorted.sort_by_key(|e| (e.occurred_at, e.event_id.clone()));

    // Key: (basis rank, group key). BTreeMap keeps output deterministic.
    let mut groups: BTreeMap<(u8, String), CorrelationGroup> = BTreeMap::new();
    for event in sorted {
        let (rank, key, basis, correlation_id, process_instance_id) =
            if let Some(cid) = &event.correlation_id {
                (
                    0,
                    cid.clone(),
                    CorrelationBasis::CorrelationId,
                    Some(cid.clone()),
                    event.process_instance_id.clone(),
                )
            } else if let Some(pid) = &event.process_instance_id {
                (
                    1,
                    pid.clone(),
                    CorrelationBasis::ProcessInstance,
                    None,
                    Some(pid.clone()),
                )
            } else {
                let bucket = event.occurred_at.div_euclid(window_ms);
                (
                    2,
                    bucket.to_string(),
                    CorrelationBasis::TimeWindow,
                    None,
                    None,
                )
            };
        let group = groups
            .entry((rank, key))
            .or_insert_with(|| CorrelationGroup {
                correlation_id,
                process_instance_id,
                basis,
                event_ids: Vec::new(),
                event_types: Vec::new(),
                started_at: event.occurred_at,
                ended_at: event.occurred_at,
            });
        group.event_ids.push(event.event_id.clone());
        if !group.event_types.contains(&event.event_type) {
            group.event_types.push(event.event_type.clone());
        }
        group.started_at = group.started_at.min(event.occurred_at);
        group.ended_at = group.ended_at.max(event.occurred_at);
        if group.process_instance_id.is_none() {
            group.process_instance_id = event.process_instance_id.clone();
        }
    }
    let mut out: Vec<CorrelationGroup> = groups.into_values().collect();
    out.sort_by_key(|g| (g.started_at, g.ended_at));
    out
}

/// Result of linking one connection to a process instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkedConnection {
    pub connection_id: String,
    pub process_instance_id: Option<String>,
    pub attribution: Attribution,
    pub confidence: f64,
    pub reason: String,
}

/// Links connections to process instances:
/// - an existing instance id that resolves -> exact, confidence 1.0;
/// - otherwise PID + lifetime overlap with exactly one candidate ->
///   inferred (snapshot attribution, §6.7);
/// - multiple candidates (PID reuse overlap) -> unknown, no guess;
/// - no candidate -> unknown.
pub fn link_connections(
    connections: &[ConnectionRecord],
    processes: &[ProcessInstance],
) -> Vec<LinkedConnection> {
    connections.iter().map(|c| link_one(c, processes)).collect()
}

fn link_one(connection: &ConnectionRecord, processes: &[ProcessInstance]) -> LinkedConnection {
    let base = |process_instance_id, attribution, confidence, reason: &str| LinkedConnection {
        connection_id: connection.id.clone(),
        process_instance_id,
        attribution,
        confidence,
        reason: reason.to_string(),
    };
    if let Some(id) = &connection.process_instance_id {
        if processes.iter().any(|p| &p.instance_id == id) {
            return base(
                Some(id.clone()),
                Attribution::Exact,
                CONFIDENCE_EXACT,
                "process_instance_id recorded by source",
            );
        }
    }
    let Some(pid) = connection.pid else {
        return base(
            None,
            Attribution::Unknown,
            CONFIDENCE_UNKNOWN,
            "connection has no pid attribution",
        );
    };
    let candidates: Vec<&ProcessInstance> = processes
        .iter()
        .filter(|p| p.pid == pid)
        .filter(|p| {
            p.started_at <= connection.last_seen
                && p.exited_at
                    .is_none_or(|exited| exited >= connection.first_seen)
        })
        .collect();
    match candidates.len() {
        1 => base(
            Some(candidates[0].instance_id.clone()),
            Attribution::Inferred,
            CONFIDENCE_INFERRED,
            "unique pid + lifetime overlap",
        ),
        0 => base(
            None,
            Attribution::Unknown,
            CONFIDENCE_UNKNOWN,
            "no process instance with this pid overlapped the connection",
        ),
        n => base(
            None,
            Attribution::Unknown,
            CONFIDENCE_AMBIGUOUS,
            &format!("ambiguous: {n} process instances with pid {pid} overlapped"),
        ),
    }
}

/// Applies unambiguous links back onto connection records in place.
/// Ambiguous/unlinked connections keep `process_instance_id` untouched and
/// are downgraded to `Unknown` attribution if they claimed otherwise.
pub fn apply_linkage(connections: &mut [ConnectionRecord], processes: &[ProcessInstance]) {
    let links = link_connections(connections, processes);
    for (connection, link) in connections.iter_mut().zip(links) {
        match link.process_instance_id {
            Some(id) => {
                connection.process_instance_id = Some(id);
                connection.attribution = link.attribution;
            }
            None => {
                if connection.process_instance_id.is_none() {
                    connection.attribution = Attribution::Unknown;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ei_common::{entity_kinds, event_types};
    use serde_json::json;

    fn event(id: &str, at: i64, correlation: Option<&str>, process: Option<&str>) -> EventEnvelope {
        let mut e = EventEnvelope::new(
            event_types::PROCESS_CREATED,
            "etw",
            "kernel",
            "h",
            entity_kinds::PROCESS_INSTANCE,
            "proc-1",
            json!({}),
        )
        .with_occurred_at(at);
        e.event_id = id.into();
        e.correlation_id = correlation.map(str::to_string);
        e.process_instance_id = process.map(str::to_string);
        e
    }

    #[test]
    fn correlate_groups_by_id_then_process_then_window() {
        let events = vec![
            event("e2", 2_000, Some("c1"), Some("proc-1")),
            event("e1", 1_000, Some("c1"), Some("proc-1")),
            event("e3", 3_000, None, Some("proc-2")),
            event("e4", 4_000, None, None),
            event("e5", 5_000, None, None),
            event("e6", 500_000, None, None),
        ];
        let groups = correlate(&events);
        assert_eq!(groups.len(), 4);
        let by_corr = groups
            .iter()
            .find(|g| g.basis == CorrelationBasis::CorrelationId)
            .unwrap();
        assert_eq!(by_corr.event_ids, ["e1", "e2"]); // occurrence order
        assert_eq!(by_corr.started_at, 1_000);
        let window = groups
            .iter()
            .filter(|g| g.basis == CorrelationBasis::TimeWindow)
            .count();
        assert_eq!(window, 2);
    }

    fn process(id: &str, pid: u32, started: i64, exited: Option<i64>) -> ProcessInstance {
        let mut p = ProcessInstance::new(id, pid, "app.exe", started);
        p.exited_at = exited;
        p
    }

    fn connection(pid: Option<u32>, first: i64, last: i64) -> ConnectionRecord {
        let mut c = ConnectionRecord::new("conn-1", "tcp", "10.0.0.2", 51000);
        c.pid = pid;
        c.first_seen = first;
        c.last_seen = last;
        c
    }

    #[test]
    fn link_exact_inferred_ambiguous_unknown() {
        let processes = vec![
            process("proc-1", 10, 100, Some(1_000)),
            process("proc-2", 10, 2_000, None), // PID reuse, later lifetime
        ];
        // Unique overlap with the first lifetime.
        let links = link_connections(&[connection(Some(10), 500, 600)], &processes);
        assert_eq!(links[0].process_instance_id.as_deref(), Some("proc-1"));
        assert_eq!(links[0].attribution, Attribution::Inferred);
        // Spans both lifetimes -> ambiguous, no guess.
        let links = link_connections(&[connection(Some(10), 500, 2_500)], &processes);
        assert_eq!(links[0].process_instance_id, None);
        assert_eq!(links[0].attribution, Attribution::Unknown);
        assert_eq!(links[0].confidence, CONFIDENCE_AMBIGUOUS);
        // No pid at all.
        let links = link_connections(&[connection(None, 500, 600)], &processes);
        assert_eq!(links[0].confidence, CONFIDENCE_UNKNOWN);
        // Recorded instance id wins as exact.
        let mut recorded = connection(Some(10), 500, 600);
        recorded.process_instance_id = Some("proc-1".into());
        let links = link_connections(&[recorded], &processes);
        assert_eq!(links[0].attribution, Attribution::Exact);
        assert_eq!(links[0].confidence, CONFIDENCE_EXACT);
    }

    #[test]
    fn apply_linkage_only_writes_unambiguous() {
        let processes = vec![process("proc-1", 10, 100, None)];
        let mut conns = vec![
            connection(Some(10), 500, 600),
            connection(Some(99), 500, 600),
        ];
        conns[1].id = "conn-2".into();
        apply_linkage(&mut conns, &processes);
        assert_eq!(conns[0].process_instance_id.as_deref(), Some("proc-1"));
        assert_eq!(conns[0].attribution, Attribution::Inferred);
        assert_eq!(conns[1].process_instance_id, None);
        assert_eq!(conns[1].attribution, Attribution::Unknown);
    }
}
