//! WFP user-mode observation (plan §6.3). Observation only — adding or
//! removing filters is control and lives in `ei-control-engine` behind
//! authorization + approval.
//!
//! Windows: opens the WFP engine (`FwpmEngineOpen0`) and subscribes to net
//! events (`FwpmNetEventSubscribe0`) when `wfp_observation_enabled` is set in
//! configuration. It is **off by default**; a disabled collector reports
//! `Disabled` health and emits nothing. The WFP bindings come from the
//! `Win32_NetworkManagement_WindowsFilteringPlatform` feature, enabled via
//! feature union in this crate's `Cargo.toml` (root workspace untouched).
//!
//! Limitation: net events are only generated for traffic that WFP auditing
//! records (drop/allow events depend on system audit policy and filter
//! configuration). An empty stream therefore means "no audited events", not
//! "no traffic" — the health message says so instead of implying coverage.

use ei_common::{Attribution, EventEnvelope};
use ei_telemetry::{
    make_event, Collector, CollectorError, CollectorResult, EventDraft, HealthTracker,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub const SOURCE_ID: &str = "network.wfp";
pub const PROVIDER: &str = "Windows Filtering Platform";
pub const EVENT_WFP_NET_EVENT: &str = "network.wfp_net_event";
/// Bounded callback buffer; overflow is counted as loss (plan §7.3).
pub const MAX_BUFFERED_EVENTS: usize = 8192;

/// FWPM_NET_EVENT_TYPE values (fwpmtypes.h) as data.
pub const NET_EVENT_TYPES: &[(i32, &str)] = &[
    (0, "ikeext_mm_failure"),
    (1, "ikeext_qm_failure"),
    (2, "ikeext_em_failure"),
    (3, "classify_drop"),
    (4, "ipsec_kernel_drop"),
    (5, "ipsec_dosp_drop"),
    (6, "classify_allow"),
    (7, "capability_drop"),
    (8, "capability_allow"),
    (9, "classify_drop_mac"),
];

pub fn net_event_type_name(value: i32) -> &'static str {
    NET_EVENT_TYPES
        .iter()
        .find(|(v, _)| *v == value)
        .map(|(_, n)| *n)
        .unwrap_or("unknown")
}

/// Header fields extracted from one FWPM_NET_EVENT1 by the callback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawWfpEvent {
    pub event_type: i32,
    pub occurred_at: i64,
    pub ip_protocol: u8,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
}

#[derive(Debug, Default)]
pub struct EventBuffer {
    queue: VecDeque<RawWfpEvent>,
    overflow_dropped: u64,
}

impl EventBuffer {
    pub fn push(&mut self, ev: RawWfpEvent) {
        if self.queue.len() >= MAX_BUFFERED_EVENTS {
            self.overflow_dropped += 1;
            return;
        }
        self.queue.push_back(ev);
    }
    pub fn drain(&mut self) -> Vec<RawWfpEvent> {
        self.queue.drain(..).collect()
    }
    pub fn take_overflow(&mut self) -> u64 {
        std::mem::take(&mut self.overflow_dropped)
    }
}

pub type SharedBuffer = Arc<Mutex<EventBuffer>>;

pub fn map_events(raw: Vec<RawWfpEvent>, host_id: &str, observed_at: i64) -> Vec<EventEnvelope> {
    raw.into_iter()
        .map(|ev| {
            let occurred = if ev.occurred_at > 0 {
                ev.occurred_at
            } else {
                observed_at
            };
            let mut draft = EventDraft::new(
                EVENT_WFP_NET_EVENT,
                occurred,
                observed_at,
                "connection",
                format!(
                    "wfp:{}:{}->{}:{}",
                    ev.local_addr, ev.local_port, ev.remote_addr, ev.remote_port
                ),
                json!({
                    "wfp_event_type": net_event_type_name(ev.event_type),
                    "ip_protocol": ev.ip_protocol,
                    "local_addr": ev.local_addr,
                    "local_port": ev.local_port,
                    "remote_addr": ev.remote_addr,
                    "remote_port": ev.remote_port,
                }),
            );
            draft.attribution = Attribution::Exact;
            draft.is_estimated = ev.occurred_at == 0;
            make_event(SOURCE_ID, PROVIDER, host_id, draft)
        })
        .collect()
}

/// Probe whether the WFP engine can be opened (no subscription, no change).
/// Used by status reporting so "unavailable" is a measured fact.
pub fn probe_engine() -> CollectorResult<()> {
    #[cfg(windows)]
    {
        windows_impl::probe_engine()
    }
    #[cfg(not(windows))]
    {
        Err(CollectorError::unavailable(
            "Windows Filtering Platform requires Windows",
        ))
    }
}

#[cfg_attr(not(windows), allow(dead_code))] // fields used by the Windows subscription path
pub struct WfpCollector {
    host_id: String,
    enabled: bool,
    health: HealthTracker,
    buffer: SharedBuffer,
    #[cfg(windows)]
    subscription: Option<windows_impl::WfpSubscription>,
}

impl WfpCollector {
    /// `enabled` comes from `wfp_observation_enabled` in configuration
    /// (default off, plan §6.3/§16).
    pub fn new(host_id: impl Into<String>, enabled: bool) -> Self {
        let mut health = HealthTracker::new(SOURCE_ID);
        if !enabled {
            health.record_disabled(
                "WFP observation disabled by configuration (wfp_observation_enabled=false)",
            );
        }
        Self {
            host_id: host_id.into(),
            enabled,
            health,
            buffer: Arc::new(Mutex::new(EventBuffer::default())),
            #[cfg(windows)]
            subscription: None,
        }
    }

    pub fn stop(&mut self) {
        #[cfg(windows)]
        if let Some(sub) = self.subscription.take() {
            sub.stop();
        }
    }
}

impl Drop for WfpCollector {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Collector for WfpCollector {
    fn id(&self) -> &'static str {
        SOURCE_ID
    }
    fn provider(&self) -> &'static str {
        PROVIDER
    }
    fn health(&self) -> ei_common::CollectorHealth {
        self.health.snapshot()
    }
    fn poll(&mut self) -> CollectorResult<Vec<EventEnvelope>> {
        if !self.enabled {
            return Ok(Vec::new());
        }
        let now = ei_telemetry::now_ms();
        #[cfg(windows)]
        {
            if self.subscription.is_none() {
                match windows_impl::WfpSubscription::start(self.buffer.clone()) {
                    Ok(sub) => self.subscription = Some(sub),
                    Err(e) => {
                        self.health.record_error(now, &e);
                        return Err(e);
                    }
                }
            }
            let (raw, overflow) = {
                let mut buf = self.buffer.lock().unwrap_or_else(|p| p.into_inner());
                (buf.drain(), buf.take_overflow())
            };
            if overflow > 0 {
                self.health.record_lost(overflow);
            }
            let events = map_events(raw, &self.host_id, now);
            self.health.record_success(now, events.len());
            Ok(events)
        }
        #[cfg(not(windows))]
        {
            let e = CollectorError::unavailable(
                "Windows Filtering Platform requires Windows; observation enabled but unavailable here",
            );
            self.health.record_error(now, &e);
            Err(e)
        }
    }
}

#[cfg(windows)]
mod windows_impl;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_by_default_emits_nothing() {
        let mut c = WfpCollector::new("host", false);
        assert_eq!(c.poll().unwrap().len(), 0);
        assert_eq!(c.health().status, "disabled");
    }

    #[test]
    fn net_event_names() {
        assert_eq!(net_event_type_name(3), "classify_drop");
        assert_eq!(net_event_type_name(6), "classify_allow");
        assert_eq!(net_event_type_name(12345), "unknown");
    }

    #[test]
    fn map_events_shape() {
        let events = map_events(
            vec![RawWfpEvent {
                event_type: 3,
                occurred_at: 500,
                ip_protocol: 6,
                local_addr: "10.0.0.2".into(),
                local_port: 1234,
                remote_addr: "8.8.8.8".into(),
                remote_port: 443,
            }],
            "host",
            1000,
        );
        assert_eq!(events[0].payload["wfp_event_type"], "classify_drop");
        assert_eq!(events[0].occurred_at, 500);
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_enabled_is_unavailable_not_fake() {
        let mut c = WfpCollector::new("host", true);
        assert!(matches!(c.poll(), Err(CollectorError::Unavailable(_))));
        assert!(probe_engine().is_err());
    }
}
