//! Sysmon adapter (plan §6.5): read-only consumption of the
//! `Microsoft-Windows-Sysmon/Operational` event log via wevtapi when Sysmon
//! is present. Sysmon is never required and its configuration is **never**
//! modified by this crate.
//!
//! The XML event parser is pure and unit-tested on any platform; only the
//! log query itself is Windows-only. Non-Windows / Sysmon absent:
//! [`CollectorError::Unavailable`] with the reason, never fabricated events.

use ei_common::{Attribution, EventEnvelope};
use ei_telemetry::{
    make_event, Collector, CollectorError, CollectorResult, EventDraft, HealthTracker,
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub const SOURCE_ID: &str = "sysmon.operational";
pub const PROVIDER: &str = "Microsoft-Windows-Sysmon";
/// Documented Sysmon operational channel name.
pub const SYSMON_CHANNEL: &str = "Microsoft-Windows-Sysmon/Operational";
/// Events fetched per poll; bounds one poll's work, backlog drains over
/// subsequent polls (record-id cursor, no loss).
pub const MAX_EVENTS_PER_POLL: usize = 256;

/// Sysmon event id → envelope event type (Sysmon documentation, as data).
pub const SYSMON_EVENT_TYPES: &[(u16, &str)] = &[
    (1, "process.created"),
    (2, "file.creation_time_changed"),
    (3, "network.connection_opened"),
    (5, "process.exited"),
    (6, "system.driver_loaded"),
    (7, "process.image_loaded"),
    (8, "process.remote_thread_created"),
    (9, "file.raw_access_read"),
    (10, "process.accessed"),
    (11, "file.created"),
    (12, "registry.key_created_or_deleted"),
    (13, "registry.value_set"),
    (14, "registry.key_renamed"),
    (15, "file.alternate_data_stream_created"),
    (17, "pipe.created"),
    (18, "pipe.connected"),
    (19, "wmi.filter_registered"),
    (20, "wmi.consumer_registered"),
    (21, "wmi.binding_created"),
    (22, "network.dns_query"),
    (23, "file.deleted"),
    (24, "clipboard.changed"),
    (25, "process.tampering_detected"),
    (26, "file.delete_detected"),
    (27, "file.executable_blocked"),
    (28, "file.shredding_blocked"),
    (29, "file.executable_detected"),
];

pub fn event_type_for_sysmon_id(id: u16) -> Option<&'static str> {
    SYSMON_EVENT_TYPES
        .iter()
        .find(|(v, _)| *v == id)
        .map(|(_, t)| *t)
}

/// One parsed Sysmon event (System section + EventData fields).
#[derive(Debug, Clone, PartialEq)]
pub struct SysmonEvent {
    pub event_id: u16,
    pub record_id: Option<u64>,
    pub occurred_at: Option<i64>,
    pub computer: Option<String>,
    pub fields: BTreeMap<String, String>,
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Text between `<tag...>` and `</tag>` (first occurrence).
fn element_text<'a>(xml: &'a str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = xml.find(&open)? + open.len();
    let after_open = &xml[start..];
    let gt = after_open.find('>')?;
    if after_open[..gt].ends_with('/') {
        return Some(String::new());
    }
    let body = &after_open[gt + 1..];
    let end = body.find(&format!("</{tag}>"))?;
    Some(unescape_xml(body[..end].trim()))
}

fn attribute<'a>(xml: &'a str, element: &str, attr: &str) -> Option<String> {
    let start = xml.find(&format!("<{element}"))?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    let tag = &rest[..end];
    let needle = format!("{attr}='");
    let alt_needle = format!("{attr}=\"");
    let (pos, quote) = match (tag.find(&needle), tag.find(&alt_needle)) {
        (Some(p), _) => (p + needle.len(), '\''),
        (None, Some(p)) => (p + alt_needle.len(), '"'),
        (None, None) => return None,
    };
    let value = &tag[pos..];
    let close = value.find(quote)?;
    Some(unescape_xml(&value[..close]))
}

/// Days since Unix epoch for a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parse an ISO-8601 UTC timestamp (`2026-12-13T20:44:37.1234567Z`, as
/// wevtapi renders `SystemTime`) to epoch ms. Fractional seconds beyond
/// milliseconds are truncated, matching storage resolution.
pub fn parse_iso8601_utc_ms(s: &str) -> Option<i64> {
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    let time = time.trim_end_matches('Z');
    let (hms, frac) = match time.split_once('.') {
        Some((h, f)) => (h, f),
        None => (time, ""),
    };
    let mut t = hms.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let minute: i64 = t.next()?.parse().ok()?;
    let second: i64 = t.next()?.parse().ok()?;
    let millis: i64 = if frac.is_empty() {
        0
    } else {
        let digits: String = frac.chars().take(3).collect();
        let mut v: i64 = digits.parse().ok()?;
        for _ in digits.len()..3 {
            v *= 10;
        }
        v
    };
    let days = days_from_civil(year, month, day);
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + millis)
}

/// Parse one Sysmon event XML document as rendered by `EvtRender`.
/// Returns `None` when there is no usable EventID (not a Sysmon event).
pub fn parse_sysmon_xml(xml: &str) -> Option<SysmonEvent> {
    let event_id: u16 = element_text(xml, "EventID")?.parse().ok()?;
    let record_id = element_text(xml, "EventRecordID").and_then(|s| s.parse().ok());
    let occurred_at =
        attribute(xml, "TimeCreated", "SystemTime").and_then(|s| parse_iso8601_utc_ms(&s));
    let computer = element_text(xml, "Computer");
    let mut fields = BTreeMap::new();
    let mut rest = xml;
    while let Some(pos) = rest.find("<Data ") {
        let after = &rest[pos..];
        let Some(name) = attribute(after, "Data", "Name") else {
            break;
        };
        let Some(gt) = after.find('>') else { break };
        if after[..gt].ends_with('/') {
            fields.insert(name, String::new());
            rest = &after[gt + 1..];
            continue;
        }
        let body = &after[gt + 1..];
        let Some(end) = body.find("</Data>") else {
            break;
        };
        fields.insert(name, unescape_xml(body[..end].trim()));
        rest = &body[end + "</Data>".len()..];
    }
    Some(SysmonEvent {
        event_id,
        record_id,
        occurred_at,
        computer,
        fields,
    })
}

/// Map a parsed Sysmon event to an envelope. Unknown Sysmon ids are kept as
/// `sysmon.event_{id}` rather than dropped — evidence first (plan §2.4).
pub fn to_envelope(ev: &SysmonEvent, host_id: &str, observed_at: i64) -> EventEnvelope {
    let event_type = event_type_for_sysmon_id(ev.event_id)
        .map(|t| t.to_string())
        .unwrap_or_else(|| format!("sysmon.event_{}", ev.event_id));
    let pid = ev
        .fields
        .get("ProcessId")
        .and_then(|s| s.parse::<u32>().ok());
    let mut payload = Map::new();
    payload.insert("sysmon_event_id".into(), json!(ev.event_id));
    payload.insert("record_id".into(), json!(ev.record_id));
    payload.insert("computer".into(), json!(ev.computer));
    for (k, v) in &ev.fields {
        payload.insert(k.clone(), Value::String(v.clone()));
    }
    let occurred = ev.occurred_at.unwrap_or(observed_at);
    let mut draft = EventDraft::new(
        event_type,
        occurred,
        observed_at,
        "process_instance",
        pid.map(|p| format!("pid:{p}"))
            .unwrap_or_else(|| "sysmon".to_string()),
        Value::Object(payload),
    );
    draft.attribution = Attribution::Exact;
    draft.is_estimated = ev.occurred_at.is_none();
    draft.raw_evidence_reference = ev.record_id.map(|id| format!("{SYSMON_CHANNEL}#{id}"));
    make_event(SOURCE_ID, PROVIDER, host_id, draft)
}

pub struct SysmonCollector {
    host_id: String,
    enabled: bool,
    health: HealthTracker,
    last_record_id: Option<u64>,
}

impl SysmonCollector {
    /// `enabled` from `sysmon_enabled` config.
    pub fn new(host_id: impl Into<String>, enabled: bool) -> Self {
        let mut health = HealthTracker::new(SOURCE_ID);
        if !enabled {
            health
                .record_disabled("Sysmon adapter disabled by configuration (sysmon_enabled=false)");
        }
        Self {
            host_id: host_id.into(),
            enabled,
            health,
            last_record_id: None,
        }
    }

    pub fn last_record_id(&self) -> Option<u64> {
        self.last_record_id
    }

    /// Convert already-fetched XML documents (the Windows query feeds this;
    /// tests feed fixtures). Advances the record-id cursor.
    pub fn ingest_xml(&mut self, documents: &[String], observed_at: i64) -> Vec<EventEnvelope> {
        let mut events = Vec::new();
        for doc in documents {
            if let Some(ev) = parse_sysmon_xml(doc) {
                if let Some(rid) = ev.record_id {
                    self.last_record_id = Some(self.last_record_id.map_or(rid, |c| c.max(rid)));
                }
                events.push(to_envelope(&ev, &self.host_id, observed_at));
            }
        }
        events
    }
}

impl Collector for SysmonCollector {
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
            match windows_impl::fetch_new_events(self.last_record_id, MAX_EVENTS_PER_POLL) {
                Ok((documents, latest_record_id, baseline_only)) => {
                    if baseline_only {
                        // First contact: establish the cursor at the newest
                        // record instead of replaying the whole log as if it
                        // happened now.
                        self.last_record_id = latest_record_id;
                        self.health.record_success(now, 0);
                        return Ok(Vec::new());
                    }
                    let events = self.ingest_xml(&documents, now);
                    self.health.record_success(now, events.len());
                    Ok(events)
                }
                Err(e) => {
                    self.health.record_error(now, &e);
                    Err(e)
                }
            }
        }
        #[cfg(not(windows))]
        {
            let e = CollectorError::unavailable(
                "Sysmon operational log requires Windows wevtapi; unavailable on this platform",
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

    const PROCESS_CREATE_XML: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'>
<System><Provider Name='Microsoft-Windows-Sysmon' Guid='{5770385f-c22a-43e0-bf4c-06f5698ffbd9}'/>
<EventID Qualifiers=''>1</EventID><Version>5</Version><Level>4</Level>
<TimeCreated SystemTime='2026-12-13T18:44:37.1234567Z'/>
<EventRecordID>98765</EventRecordID><Channel>Microsoft-Windows-Sysmon/Operational</Channel>
<Computer>DESKTOP-TEST</Computer></System>
<EventData><Data Name='RuleName'>-</Data><Data Name='UtcTime'>2026-12-13 18:44:37.123</Data>
<Data Name='ProcessGuid'>{aaaaaaaa-1111-2222-3333-444444444444}</Data>
<Data Name='ProcessId'>4242</Data><Data Name='Image'>C:\Windows\System32\cmd.exe</Data>
<Data Name='CommandLine'>cmd.exe /c echo a &amp;&amp; b</Data>
<Data Name='ParentProcessId'>1000</Data><Data Name='ParentImage'>C:\Windows\explorer.exe</Data>
</EventData></Event>"#;

    const DNS_XML: &str = r#"<Event><System><EventID>22</EventID>
<TimeCreated SystemTime='2026-01-01T00:00:00.0000000Z'/><EventRecordID>10</EventRecordID>
<Computer>HOST</Computer></System><EventData>
<Data Name='ProcessId'>77</Data><Data Name='QueryName'>example.com</Data>
<Data Name='QueryResults'>::ffff:93.184.216.34;</Data></EventData></Event>"#;

    #[test]
    fn parse_process_create() {
        let ev = parse_sysmon_xml(PROCESS_CREATE_XML).unwrap();
        assert_eq!(ev.event_id, 1);
        assert_eq!(ev.record_id, Some(98765));
        assert_eq!(ev.computer.as_deref(), Some("DESKTOP-TEST"));
        assert_eq!(ev.fields["Image"], r"C:\Windows\System32\cmd.exe");
        assert_eq!(ev.fields["CommandLine"], "cmd.exe /c echo a && b");
        assert!(ev.occurred_at.is_some());
        let env = to_envelope(&ev, "host", 999);
        assert_eq!(env.event_type, "process.created");
        assert_eq!(env.entity_id, "pid:4242");
        assert_eq!(
            env.raw_evidence_reference.as_deref(),
            Some("Microsoft-Windows-Sysmon/Operational#98765")
        );
    }

    #[test]
    fn parse_dns_query_keeps_hostname() {
        // Unlike IP-Helper inference, Sysmon really observes the query name.
        let ev = parse_sysmon_xml(DNS_XML).unwrap();
        let env = to_envelope(&ev, "host", 999);
        assert_eq!(env.event_type, "network.dns_query");
        assert_eq!(env.payload["QueryName"], "example.com");
        assert_eq!(env.attribution, Attribution::Exact);
    }

    #[test]
    fn iso8601_parsing() {
        assert_eq!(parse_iso8601_utc_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_utc_ms("1970-01-02T00:00:00.5000000Z"),
            Some(86_400_500)
        );
        // 2026-12-13T18:44:37.123Z, cross-checked against known epoch math.
        assert_eq!(
            parse_iso8601_utc_ms("2026-12-13T18:44:37.1234567Z"),
            Some(1_797_187_477_123)
        );
        assert_eq!(parse_iso8601_utc_ms("not a date"), None);
    }

    #[test]
    fn unknown_sysmon_id_is_kept_not_dropped() {
        let xml = "<Event><System><EventID>250</EventID></System><EventData/></Event>";
        let ev = parse_sysmon_xml(xml).unwrap();
        assert_eq!(to_envelope(&ev, "h", 1).event_type, "sysmon.event_250");
    }

    #[test]
    fn cursor_advances() {
        let mut c = SysmonCollector::new("host", true);
        let events = c.ingest_xml(&[PROCESS_CREATE_XML.to_string()], 1000);
        assert_eq!(events.len(), 1);
        assert_eq!(c.last_record_id(), Some(98765));
    }

    #[test]
    fn disabled_emits_nothing() {
        let mut c = SysmonCollector::new("host", false);
        assert!(c.poll().unwrap().is_empty());
        assert_eq!(c.health().status, "disabled");
    }
}
