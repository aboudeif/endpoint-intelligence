//! ETW collector (plan §6.1): a real-time ETW session subscribed to the
//! Microsoft-Windows-Kernel-Process provider.
//!
//! Windows implementation: `StartTraceW` + `EnableTraceEx2` +
//! `OpenTraceW`/`ProcessTrace` on a dedicated thread, `EVENT_RECORD`
//! callback extracting header fields, `QueryTraceW` for lost-event/buffer
//! counters, clean stop via `ControlTraceW(EVENT_CONTROL_CODE_STOP)`.
//!
//! Honest limitation: payloads are **not** TDH-decoded in this round, so
//! events carry the provider event id, the subject PID from the event
//! header, and the header timestamp — not image name/path/command line.
//! Those enrichments come from the Toolhelp32 snapshot collector; the ETW
//! stream's value here is precise start/stop timing between polls. TDH
//! decoding (`TdhGetEventInformation`) is the documented follow-up.
//!
//! Non-Windows: [`CollectorError::Unavailable`], never fabricated events.

use ei_common::{Attribution, EventEnvelope};
use ei_telemetry::{
    make_event, Collector, CollectorError, CollectorResult, EventDraft, HealthTracker,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

pub const SOURCE_ID: &str = "process.etw";
pub const PROVIDER: &str = "Microsoft-Windows-Kernel-Process";
/// Provider GUID for Microsoft-Windows-Kernel-Process (documented by
/// Microsoft; kept as data here, parsed by the Windows layer).
pub const KERNEL_PROCESS_PROVIDER_GUID: &str = "{22FB2CD6-0E7B-422B-A0C7-2FAD1FD0E716}";
/// Default ETW session name; the runtime may override it from configuration.
pub const DEFAULT_SESSION_NAME: &str = "EndpointIntelligence-KernelProcess";
/// Bounded callback buffer (plan §7.3): overflow is counted as loss and
/// surfaced in health, never silently dropped or unbounded.
pub const MAX_BUFFERED_EVENTS: usize = 8192;

pub const EVENT_PROCESS_STARTED: &str = "process.created";
pub const EVENT_PROCESS_EXITED: &str = "process.exited";
pub const EVENT_THREAD_STARTED: &str = "process.thread_started";
pub const EVENT_THREAD_EXITED: &str = "process.thread_exited";
pub const EVENT_IMAGE_LOADED: &str = "process.image_loaded";
pub const EVENT_IMAGE_UNLOADED: &str = "process.image_unloaded";

/// Kernel-Process provider event-id → envelope event type. Data table (plan
/// §6 data-separate-from-code); ids per the provider manifest. Unmapped ids
/// are counted and skipped rather than emitted as meaningless events.
pub const EVENT_ID_MAP: &[(u16, &str)] = &[
    (1, EVENT_PROCESS_STARTED),
    (2, EVENT_PROCESS_EXITED),
    (3, EVENT_THREAD_STARTED),
    (4, EVENT_THREAD_EXITED),
    (5, EVENT_IMAGE_LOADED),
    (6, EVENT_IMAGE_UNLOADED),
];

pub fn event_type_for_id(event_id: u16) -> Option<&'static str> {
    EVENT_ID_MAP
        .iter()
        .find(|(id, _)| *id == event_id)
        .map(|(_, t)| *t)
}

/// One header-only ETW observation, as extracted by the callback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawEtwEvent {
    pub provider_event_id: u16,
    /// Subject process from the EVENT_RECORD header.
    pub pid: u32,
    pub thread_id: u32,
    /// Header timestamp converted to epoch ms by the Windows layer;
    /// 0 when conversion was not possible.
    pub occurred_at: i64,
}

/// Shared callback sink. The ETW callback thread pushes; `poll` drains.
#[derive(Debug, Default)]
pub struct EventBuffer {
    queue: VecDeque<RawEtwEvent>,
    overflow_dropped: u64,
    unmapped: u64,
}

impl EventBuffer {
    pub fn push(&mut self, ev: RawEtwEvent) {
        if event_type_for_id(ev.provider_event_id).is_none() {
            self.unmapped += 1;
            return;
        }
        if self.queue.len() >= MAX_BUFFERED_EVENTS {
            self.overflow_dropped += 1;
            return;
        }
        self.queue.push_back(ev);
    }
    pub fn drain(&mut self) -> Vec<RawEtwEvent> {
        self.queue.drain(..).collect()
    }
    pub fn take_overflow(&mut self) -> u64 {
        std::mem::take(&mut self.overflow_dropped)
    }
    pub fn unmapped(&self) -> u64 {
        self.unmapped
    }
}

pub type SharedBuffer = Arc<Mutex<EventBuffer>>;

/// Map raw header observations to envelopes. Attribution is Exact for the
/// fact/timing (kernel provider), with the payload explicitly stating that
/// image identity was not TDH-decoded.
pub fn map_events(raw: Vec<RawEtwEvent>, host_id: &str, observed_at: i64) -> Vec<EventEnvelope> {
    raw.into_iter()
        .filter_map(|ev| {
            let event_type = event_type_for_id(ev.provider_event_id)?;
            let occurred = if ev.occurred_at > 0 {
                ev.occurred_at
            } else {
                observed_at
            };
            let mut draft = EventDraft::new(
                event_type,
                occurred,
                observed_at,
                "process_instance",
                format!("pid:{}", ev.pid),
                json!({
                    "pid": ev.pid,
                    "thread_id": ev.thread_id,
                    "provider_event_id": ev.provider_event_id,
                    "provider_guid": KERNEL_PROCESS_PROVIDER_GUID,
                    "payload_decoded": false,
                    "limitation": "ETW header fields only; image identity from snapshot collector",
                }),
            );
            draft.attribution = Attribution::Exact;
            draft.is_estimated = ev.occurred_at == 0;
            Some(make_event(SOURCE_ID, PROVIDER, host_id, draft))
        })
        .collect()
}

/// ETW session collector. On Windows the session starts lazily on first
/// poll; `stop` (also on drop) ends it cleanly.
#[cfg_attr(not(windows), allow(dead_code))] // fields used by the Windows session path
pub struct EtwCollector {
    host_id: String,
    session_name: String,
    health: HealthTracker,
    buffer: SharedBuffer,
    #[cfg(windows)]
    session: Option<windows_impl::EtwSession>,
    last_lost_events: u64,
    last_lost_buffers: u64,
}

impl EtwCollector {
    pub fn new(host_id: impl Into<String>, session_name: impl Into<String>) -> Self {
        Self {
            host_id: host_id.into(),
            session_name: session_name.into(),
            health: HealthTracker::new(SOURCE_ID),
            buffer: Arc::new(Mutex::new(EventBuffer::default())),
            #[cfg(windows)]
            session: None,
            last_lost_events: 0,
            last_lost_buffers: 0,
        }
    }

    pub fn session_name(&self) -> &str {
        &self.session_name
    }

    /// (lost_events, lost_buffers) as last reported by QueryTraceW.
    pub fn lost_counters(&self) -> (u64, u64) {
        (self.last_lost_events, self.last_lost_buffers)
    }

    pub fn stop(&mut self) {
        #[cfg(windows)]
        if let Some(session) = self.session.take() {
            session.stop();
        }
    }
}

impl Drop for EtwCollector {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Collector for EtwCollector {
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
        let now = ei_telemetry::now_ms();
        #[cfg(windows)]
        {
            if self.session.is_none() {
                match windows_impl::EtwSession::start(&self.session_name, self.buffer.clone()) {
                    Ok(session) => self.session = Some(session),
                    Err(e) => {
                        self.health.record_error(now, &e);
                        return Err(e);
                    }
                }
            }
            if let Some(session) = &self.session {
                if let Ok((lost_events, lost_buffers)) = session.lost_counters() {
                    let delta = lost_events.saturating_sub(self.last_lost_events)
                        + lost_buffers.saturating_sub(self.last_lost_buffers);
                    if delta > 0 {
                        self.health.record_lost(delta);
                    }
                    self.last_lost_events = lost_events;
                    self.last_lost_buffers = lost_buffers;
                }
            }
        }
        #[cfg(not(windows))]
        {
            let e = CollectorError::unavailable(
                "ETW real-time sessions require Windows; this platform has no ETW collector",
            );
            self.health.record_error(now, &e);
            Err(e)
        }
        #[cfg(windows)]
        {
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
    }
}

#[cfg(windows)]
mod windows_impl;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_id_mapping() {
        assert_eq!(event_type_for_id(1), Some(EVENT_PROCESS_STARTED));
        assert_eq!(event_type_for_id(2), Some(EVENT_PROCESS_EXITED));
        assert_eq!(event_type_for_id(999), None);
    }

    #[test]
    fn buffer_bounds_and_counts() {
        let mut buf = EventBuffer::default();
        buf.push(RawEtwEvent {
            provider_event_id: 999,
            pid: 1,
            thread_id: 1,
            occurred_at: 0,
        });
        assert_eq!(buf.unmapped(), 1);
        for _ in 0..(MAX_BUFFERED_EVENTS + 5) {
            buf.push(RawEtwEvent {
                provider_event_id: 1,
                pid: 1,
                thread_id: 1,
                occurred_at: 0,
            });
        }
        assert_eq!(buf.take_overflow(), 5);
        assert_eq!(buf.drain().len(), MAX_BUFFERED_EVENTS);
    }

    #[test]
    fn map_events_honest_payload() {
        let events = map_events(
            vec![RawEtwEvent {
                provider_event_id: 1,
                pid: 4242,
                thread_id: 7,
                occurred_at: 1234,
            }],
            "host",
            2000,
        );
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].occurred_at, 1234);
        assert_eq!(events[0].payload["payload_decoded"], false);
        assert_eq!(events[0].entity_id, "pid:4242");
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_poll_is_honest_unavailable() {
        let mut c = EtwCollector::new("host", DEFAULT_SESSION_NAME);
        assert!(matches!(c.poll(), Err(CollectorError::Unavailable(_))));
        assert_eq!(c.health().status, "unavailable");
    }
}
