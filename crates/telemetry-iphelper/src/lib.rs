//! IP Helper collector (plan §6.2): TCP/UDP tables for IPv4 and IPv6 with
//! owning PID and TCP state, diffed into connection events.
//!
//! Limitation (plan §6.2): snapshots, not an event stream — connections
//! shorter than the poll interval can be missed, and per-connection byte
//! counts are not exposed by these tables, so `bytes_sent/received` stay 0
//! rather than being estimated. Flow byte counts belong to WFP/ETW sources.

use ei_common::ConnectionRecord;
use ei_telemetry::{Collector, CollectorError, CollectorResult, HealthTracker};
use std::collections::HashSet;

pub use ei_network_intelligence::{dns_observations, tcp_state_name, SOURCE_ID};

pub const PROVIDER: &str = ei_network_intelligence::PROVIDER;

/// Enumerate current TCP+UDP endpoints (v4+v6) with owning PIDs.
/// `first_seen`/`last_seen` are stamped by the collector merge step.
pub fn snapshot_connections() -> CollectorResult<Vec<ConnectionRecord>> {
    #[cfg(windows)]
    {
        windows_impl::snapshot_connections()
    }
    #[cfg(not(windows))]
    {
        Err(CollectorError::unavailable(
            "IP Helper connection tables require Windows; this platform has no network collector",
        ))
    }
}

/// Polling collector with first/last-seen tracking and DNS inference for
/// newly opened port-53 connections only.
pub struct IpHelperCollector {
    host_id: String,
    health: HealthTracker,
    prev: Vec<ConnectionRecord>,
    first_poll: bool,
}

impl IpHelperCollector {
    pub fn new(host_id: impl Into<String>) -> Self {
        Self {
            host_id: host_id.into(),
            health: HealthTracker::new(SOURCE_ID),
            prev: Vec::new(),
            first_poll: true,
        }
    }

    pub fn latest_connections(&self) -> &[ConnectionRecord] {
        &self.prev
    }

    /// Feed an externally obtained snapshot; returns diff + DNS events.
    pub fn ingest_snapshot(
        &mut self,
        curr: Vec<ConnectionRecord>,
        observed_at: i64,
    ) -> Vec<ei_common::EventEnvelope> {
        let merged = ei_network_intelligence::merge_seen(&self.prev, curr, observed_at);
        let events = if self.first_poll {
            // Baseline: pre-existing connections did not "open" now.
            Vec::new()
        } else {
            let prev_ids: HashSet<&str> = self.prev.iter().map(|c| c.id.as_str()).collect();
            let opened: Vec<ConnectionRecord> = merged
                .iter()
                .filter(|c| !prev_ids.contains(c.id.as_str()))
                .cloned()
                .collect();
            let mut ev = ei_network_intelligence::diff_connections(
                &self.prev,
                &merged,
                &self.host_id,
                observed_at,
            );
            ev.extend(ei_network_intelligence::dns_observations(
                &opened,
                &self.host_id,
                observed_at,
            ));
            ev
        };
        self.first_poll = false;
        self.prev = merged;
        events
    }
}

impl Collector for IpHelperCollector {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }
    fn provider(&self) -> &'static str {
        PROVIDER
    }
    fn health(&self) -> ei_common::CollectorHealth {
        self.health.snapshot()
    }
    fn poll(&mut self) -> CollectorResult<Vec<ei_common::EventEnvelope>> {
        let now = ei_telemetry::now_ms();
        match snapshot_connections() {
            Ok(curr) => {
                let events = self.ingest_snapshot(curr, now);
                self.health.record_success(now, events.len());
                Ok(events)
            }
            Err(e) => {
                self.health.record_error(now, &e);
                Err(e)
            }
        }
    }
}

#[cfg(windows)]
mod windows_impl;

#[cfg(test)]
mod tests {
    use super::*;
    use ei_common::Attribution;

    fn conn(id: &str, remote_port: u16) -> ConnectionRecord {
        ConnectionRecord {
            id: id.into(),
            process_instance_id: None,
            pid: Some(7),
            protocol: "udp".into(),
            local_addr: "0.0.0.0".into(),
            local_port: 53_000,
            remote_addr: Some("8.8.8.8".into()),
            remote_port: Some(remote_port),
            state: "bound".into(),
            bytes_sent: 0,
            bytes_received: 0,
            first_seen: 0,
            last_seen: 0,
            attribution: Attribution::Exact,
        }
    }

    #[test]
    fn baseline_then_dns_only_for_new() {
        let mut c = IpHelperCollector::new("host");
        assert!(c.ingest_snapshot(vec![conn("a", 53)], 1000).is_empty());
        // Same connection again: no re-emitted DNS inference.
        assert!(c.ingest_snapshot(vec![conn("a", 53)], 2000).is_empty());
        // New DNS connection: opened + dns_observed.
        let events = c.ingest_snapshot(vec![conn("a", 53), conn("b", 53)], 3000);
        assert_eq!(events.len(), 2);
        assert_eq!(c.latest_connections()[0].first_seen, 1000);
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_snapshot_is_honest_unavailable() {
        assert!(matches!(
            snapshot_connections(),
            Err(CollectorError::Unavailable(_))
        ));
    }
}
