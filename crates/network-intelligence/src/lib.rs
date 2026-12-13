//! Network intelligence model (plan §5.8–§5.9): connection identity,
//! snapshot diffing into events, and honest DNS inference.
//!
//! DNS limitation, stated plainly: IP Helper snapshots cannot see DNS query
//! names. [`dns_observations`] therefore only reports "this process talked to
//! a DNS server (port 53)" as an *inferred* observation — it never invents a
//! hostname. Real query names require the DNS-Client ETW provider or Sysmon,
//! which are separate collectors.

use ei_common::{Attribution, ConnectionRecord, EventEnvelope};
use ei_telemetry::{make_event, EventDraft, CONFIDENCE_INFERRED, CONFIDENCE_SNAPSHOT_DIFF};
use serde_json::json;
use std::collections::HashMap;

pub const SOURCE_ID: &str = "network.iphelper";
pub const PROVIDER: &str = "IP Helper";
pub const EVENT_CONNECTION_OPENED: &str = "network.connection_opened";
pub const EVENT_CONNECTION_CLOSED: &str = "network.connection_closed";
pub const EVENT_CONNECTION_STATE_CHANGED: &str = "network.connection_state_changed";
pub const EVENT_DNS_OBSERVED: &str = "network.dns_query";

/// Well-known DNS port (IANA). Traffic to it is *inferred* to be DNS.
pub const DNS_PORT: u16 = 53;

/// TCP state name from the MIB_TCP_STATE value (`MIB_TCP_STATE_*` in
/// ipifcons.h). Pure and table-driven so it is tested on any platform.
pub fn tcp_state_name(state: u32) -> &'static str {
    match state {
        1 => "closed",
        2 => "listen",
        3 => "syn_sent",
        4 => "syn_received",
        5 => "established",
        6 => "fin_wait_1",
        7 => "fin_wait_2",
        8 => "close_wait",
        9 => "closing",
        10 => "last_ack",
        11 => "time_wait",
        12 => "delete_tcb",
        _ => "unknown",
    }
}

/// Stable connection identity across snapshots: protocol + endpoints + owner.
/// The owning PID is part of the key because the same 4-tuple can be reused
/// by another process; first/last-seen are tracked by the collector.
pub fn connection_id(c: &ConnectionRecord) -> String {
    format!(
        "{}:{}:{}->{}:{}:pid{}",
        c.protocol,
        c.local_addr,
        c.local_port,
        c.remote_addr.as_deref().unwrap_or("-"),
        c.remote_port
            .map(|p| p.to_string())
            .unwrap_or_else(|| "-".into()),
        c.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into()),
    )
}

fn connection_payload(c: &ConnectionRecord) -> serde_json::Value {
    json!({
        "id": c.id,
        "pid": c.pid,
        "process_instance_id": c.process_instance_id,
        "protocol": c.protocol,
        "local_addr": c.local_addr,
        "local_port": c.local_port,
        "remote_addr": c.remote_addr,
        "remote_port": c.remote_port,
        "state": c.state,
        "bytes_sent": c.bytes_sent,
        "bytes_received": c.bytes_received,
        "first_seen": c.first_seen,
        "last_seen": c.last_seen,
    })
}

fn connection_event(
    event_type: &str,
    c: &ConnectionRecord,
    host_id: &str,
    observed_at: i64,
) -> EventEnvelope {
    let mut draft = EventDraft::new(
        event_type,
        observed_at,
        observed_at,
        "connection",
        c.id.clone(),
        connection_payload(c),
    );
    draft.process_instance_id = c.process_instance_id.clone();
    draft.attribution = c.attribution.clone();
    draft.confidence = CONFIDENCE_SNAPSHOT_DIFF;
    // Open/close happened somewhere inside the poll interval.
    draft.is_estimated = true;
    make_event(SOURCE_ID, PROVIDER, host_id, draft)
}

/// Diff two connection snapshots: opened, closed, and TCP state changes.
/// UDP endpoints have no state machine (plan §5.8); they only open/close.
pub fn diff_connections(
    prev: &[ConnectionRecord],
    curr: &[ConnectionRecord],
    host_id: &str,
    observed_at: i64,
) -> Vec<EventEnvelope> {
    let prev_by_id: HashMap<&str, &ConnectionRecord> =
        prev.iter().map(|c| (c.id.as_str(), c)).collect();
    let curr_by_id: HashMap<&str, &ConnectionRecord> =
        curr.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut events = Vec::new();
    for c in curr {
        match prev_by_id.get(c.id.as_str()) {
            None => events.push(connection_event(
                EVENT_CONNECTION_OPENED,
                c,
                host_id,
                observed_at,
            )),
            Some(old) if old.state != c.state => {
                let mut ev =
                    connection_event(EVENT_CONNECTION_STATE_CHANGED, c, host_id, observed_at);
                ev.payload["previous_state"] = json!(old.state);
                events.push(ev);
            }
            _ => {}
        }
    }
    for c in prev {
        if !curr_by_id.contains_key(c.id.as_str()) {
            events.push(connection_event(
                EVENT_CONNECTION_CLOSED,
                c,
                host_id,
                observed_at,
            ));
        }
    }
    events
}

/// Inferred DNS observations from connections to port 53. Only *new*
/// connections (as judged by the caller passing the opened set, or all
/// current connections on first sight) should be passed to avoid re-emitting
/// the same inference every poll. No hostname is claimed.
pub fn dns_observations(
    connections: &[ConnectionRecord],
    host_id: &str,
    observed_at: i64,
) -> Vec<EventEnvelope> {
    connections
        .iter()
        .filter(|c| c.remote_port == Some(DNS_PORT))
        .map(|c| {
            let mut draft = EventDraft::new(
                EVENT_DNS_OBSERVED,
                observed_at,
                observed_at,
                "dns_observation",
                c.id.clone(),
                json!({
                    "pid": c.pid,
                    "process_instance_id": c.process_instance_id,
                    "protocol": c.protocol,
                    "dns_server": c.remote_addr,
                    "dns_port": DNS_PORT,
                    "hostname": null,
                    "limitation": "inferred from port 53 traffic; query name not observed by IP Helper",
                }),
            );
            draft.process_instance_id = c.process_instance_id.clone();
            draft.attribution = Attribution::Inferred;
            draft.confidence = CONFIDENCE_INFERRED;
            draft.is_estimated = true;
            make_event(SOURCE_ID, PROVIDER, host_id, draft)
        })
        .collect()
}

/// Merge a fresh snapshot with previously seen connections, preserving
/// `first_seen` and refreshing `last_seen`. Returns the merged set; the
/// caller diffs old vs merged for events.
pub fn merge_seen(
    prev: &[ConnectionRecord],
    curr: Vec<ConnectionRecord>,
    observed_at: i64,
) -> Vec<ConnectionRecord> {
    let prev_by_id: HashMap<&str, &ConnectionRecord> =
        prev.iter().map(|c| (c.id.as_str(), c)).collect();
    curr.into_iter()
        .map(|mut c| {
            c.first_seen = prev_by_id
                .get(c.id.as_str())
                .map(|old| old.first_seen)
                .unwrap_or(observed_at);
            c.last_seen = observed_at;
            c
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(id: &str, state: &str, remote_port: u16) -> ConnectionRecord {
        ConnectionRecord {
            id: id.into(),
            process_instance_id: Some("pid:7@100".into()),
            pid: Some(7),
            protocol: "tcp".into(),
            local_addr: "192.168.1.5".into(),
            local_port: 50_000,
            remote_addr: Some("93.184.216.34".into()),
            remote_port: Some(remote_port),
            state: state.into(),
            bytes_sent: 0,
            bytes_received: 0,
            first_seen: 100,
            last_seen: 100,
            attribution: Attribution::Exact,
        }
    }

    #[test]
    fn tcp_state_names() {
        assert_eq!(tcp_state_name(2), "listen");
        assert_eq!(tcp_state_name(5), "established");
        assert_eq!(tcp_state_name(11), "time_wait");
        assert_eq!(tcp_state_name(99), "unknown");
    }

    #[test]
    fn diff_open_close_state() {
        let prev = vec![conn("a", "established", 443), conn("b", "established", 80)];
        let curr = vec![conn("a", "close_wait", 443), conn("c", "syn_sent", 443)];
        let events = diff_connections(&prev, &curr, "host", 1000);
        let kinds: Vec<&str> = events.iter().map(|e| e.event_type.as_str()).collect();
        assert!(kinds.contains(&EVENT_CONNECTION_STATE_CHANGED));
        assert!(kinds.contains(&EVENT_CONNECTION_OPENED));
        assert!(kinds.contains(&EVENT_CONNECTION_CLOSED));
        let changed = events
            .iter()
            .find(|e| e.event_type == EVENT_CONNECTION_STATE_CHANGED)
            .unwrap();
        assert_eq!(changed.payload["previous_state"], "established");
    }

    #[test]
    fn dns_inference_is_labelled_and_nameless() {
        let conns = vec![conn("d", "established", 53), conn("h", "established", 443)];
        let events = dns_observations(&conns, "host", 1000);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].attribution, Attribution::Inferred);
        assert!(events[0].payload["hostname"].is_null());
        assert!(events[0].is_estimated);
    }

    #[test]
    fn merge_preserves_first_seen() {
        let prev = vec![conn("a", "established", 443)];
        let merged = merge_seen(&prev, vec![conn("a", "established", 443)], 5000);
        assert_eq!(merged[0].first_seen, 100);
        assert_eq!(merged[0].last_seen, 5000);
    }

    #[test]
    fn connection_id_includes_owner() {
        let mut a = conn("", "established", 443);
        let id_a = connection_id(&a);
        a.pid = Some(8);
        assert_ne!(id_a, connection_id(&a));
    }
}
