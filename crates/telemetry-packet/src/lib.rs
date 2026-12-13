//! Packet capture adapter over Windows Packet Monitor (`pktmon.exe`),
//! plan §6.4/§5.10. **Never on by default**: starting a capture requires
//! both configuration enablement and an explicit approval flag passed by
//! the caller (the runtime only sets it after an authorized control
//! request). Capture writes an `.etl` evidence file; this adapter reports
//! session state and packet counters parsed from `pktmon` output — it does
//! not decode payloads and cannot decrypt TLS (plan §5.10).

use ei_common::{Attribution, EventEnvelope};
use ei_telemetry::{
    make_event, Collector, CollectorError, CollectorResult, EventDraft, HealthTracker,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SOURCE_ID: &str = "network.packet";
pub const PROVIDER: &str = "Windows Packet Monitor (pktmon)";
pub const EVENT_CAPTURE_STARTED: &str = "network.packet_capture_started";
pub const EVENT_CAPTURE_STOPPED: &str = "network.packet_capture_stopped";
/// pktmon ships in System32 on Windows 10 1809+ / Windows 11.
pub const PKTMON_EXE: &str = "pktmon.exe";
/// Default capture file name inside the configured data directory.
pub const DEFAULT_CAPTURE_FILE: &str = "packet-capture.etl";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PacketCounters {
    pub packets_captured: Option<u64>,
    pub packets_dropped: Option<u64>,
    pub raw_output: String,
}

/// Parse counters from `pktmon stop` / `pktmon status` output. The tool's
/// text varies by Windows build and locale, so parsing is best-effort:
/// unknown fields stay `None` and the raw output is preserved as evidence.
pub fn parse_pktmon_output(output: &str) -> PacketCounters {
    let mut captured = None;
    let mut dropped = None;
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        let number = line
            .split(|c: char| !(c.is_ascii_digit() || c == ','))
            .filter(|s| s.chars().any(|c| c.is_ascii_digit()))
            .last()
            .and_then(|s| s.replace(',', "").parse::<u64>().ok());
        if lower.contains("packet") && (lower.contains("captured") || lower.contains("count")) {
            if captured.is_none() {
                captured = number;
            }
        }
        if lower.contains("drop") && dropped.is_none() {
            dropped = number;
        }
    }
    PacketCounters {
        packets_captured: captured,
        packets_dropped: dropped,
        raw_output: output.to_string(),
    }
}

/// Locate pktmon.exe: System32 first (the documented location), then PATH.
pub fn find_pktmon() -> Option<PathBuf> {
    if let Ok(system_root) = std::env::var("SystemRoot") {
        let candidate = Path::new(&system_root).join("System32").join(PKTMON_EXE);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(PKTMON_EXE))
        .find(|candidate| candidate.is_file())
}

fn run_pktmon(exe: &Path, args: &[&str]) -> CollectorResult<String> {
    let output = Command::new(exe)
        .args(args)
        .output()
        .map_err(|e| CollectorError::failed(format!("running {}: {e}", exe.display())))?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        Ok(text)
    } else {
        // pktmon requires elevation; surface that honestly.
        let lower = text.to_ascii_lowercase();
        if lower.contains("administrator")
            || lower.contains("elevat")
            || lower.contains("access is denied")
        {
            Err(CollectorError::PermissionDenied(format!(
                "pktmon {} requires elevation: {}",
                args.join(" "),
                text.trim()
            )))
        } else {
            Err(CollectorError::failed(format!(
                "pktmon {} failed ({}): {}",
                args.join(" "),
                output.status,
                text.trim()
            )))
        }
    }
}

pub struct PacketCollector {
    host_id: String,
    enabled: bool,
    capture_path: PathBuf,
    health: HealthTracker,
    capturing: bool,
    pending: Vec<EventEnvelope>,
}

impl PacketCollector {
    /// `enabled` from `packet_capture_enabled` config (default off);
    /// `capture_path` under the configured data directory.
    pub fn new(host_id: impl Into<String>, enabled: bool, capture_path: PathBuf) -> Self {
        let mut health = HealthTracker::new(SOURCE_ID);
        if !enabled {
            health.record_disabled(
                "packet capture disabled by configuration (packet_capture_enabled=false)",
            );
        }
        Self {
            host_id: host_id.into(),
            enabled,
            capture_path,
            health,
            capturing: false,
            pending: Vec::new(),
        }
    }

    pub fn is_capturing(&self) -> bool {
        self.capturing
    }
    pub fn capture_path(&self) -> &Path {
        &self.capture_path
    }

    /// Start capture. Requires config enablement **and** `approved`
    /// (explicit authorized request); either missing is an error, never a
    /// silent no-op that looks like success.
    pub fn start_capture(&mut self, approved: bool) -> CollectorResult<()> {
        if !self.enabled {
            return Err(CollectorError::unavailable(
                "packet capture is disabled by configuration",
            ));
        }
        if !approved {
            return Err(CollectorError::PermissionDenied(
                "packet capture requires explicit approval".into(),
            ));
        }
        if self.capturing {
            return Ok(());
        }
        let exe = find_pktmon().ok_or_else(|| {
            CollectorError::unavailable("pktmon.exe not found (Windows Packet Monitor absent)")
        })?;
        if let Some(parent) = self.capture_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CollectorError::failed(format!("creating capture directory: {e}")))?;
        }
        let file = self.capture_path.to_string_lossy().into_owned();
        // pktmon start --capture --file-name <path> (documented CLI).
        run_pktmon(&exe, &["start", "--capture", "--file-name", &file])?;
        self.capturing = true;
        let now = ei_telemetry::now_ms();
        let mut draft = EventDraft::new(
            EVENT_CAPTURE_STARTED,
            now,
            now,
            "packet_capture",
            file.clone(),
            json!({ "capture_file": file, "tool": PKTMON_EXE }),
        );
        draft.attribution = Attribution::Exact;
        draft.raw_evidence_reference = Some(file);
        self.pending
            .push(make_event(SOURCE_ID, PROVIDER, &self.host_id, draft));
        Ok(())
    }

    /// Stop capture and report counters parsed from pktmon's output.
    pub fn stop_capture(&mut self) -> CollectorResult<PacketCounters> {
        if !self.capturing {
            return Ok(PacketCounters {
                packets_captured: None,
                packets_dropped: None,
                raw_output: String::new(),
            });
        }
        let exe = find_pktmon().ok_or_else(|| {
            CollectorError::unavailable("pktmon.exe not found while stopping capture")
        })?;
        let output = run_pktmon(&exe, &["stop"])?;
        self.capturing = false;
        let counters = parse_pktmon_output(&output);
        let now = ei_telemetry::now_ms();
        let file = self.capture_path.to_string_lossy().into_owned();
        let mut draft = EventDraft::new(
            EVENT_CAPTURE_STOPPED,
            now,
            now,
            "packet_capture",
            file.clone(),
            json!({
                "capture_file": file,
                "packets_captured": counters.packets_captured,
                "packets_dropped": counters.packets_dropped,
            }),
        );
        draft.attribution = Attribution::Exact;
        draft.raw_evidence_reference = Some(file);
        self.pending
            .push(make_event(SOURCE_ID, PROVIDER, &self.host_id, draft));
        Ok(counters)
    }
}

impl Collector for PacketCollector {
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
        // Packet capture is session-based, not a poll source: poll only
        // drains lifecycle events. It never starts capture on its own.
        let now = ei_telemetry::now_ms();
        let events = std::mem::take(&mut self.pending);
        if self.enabled {
            self.health.record_success(now, events.len());
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_counters() {
        let out = "Packet capture started.\nPackets captured: 1,234\nPackets dropped: 5\n";
        let c = parse_pktmon_output(out);
        assert_eq!(c.packets_captured, Some(1234));
        assert_eq!(c.packets_dropped, Some(5));
        let unknown = parse_pktmon_output("something else entirely");
        assert_eq!(unknown.packets_captured, None);
        assert_eq!(unknown.packets_dropped, None);
    }

    #[test]
    fn start_requires_enable_and_approval() {
        let mut off = PacketCollector::new("host", false, PathBuf::from("x.etl"));
        assert!(matches!(
            off.start_capture(true),
            Err(CollectorError::Unavailable(_))
        ));
        assert_eq!(off.health().status, "disabled");
        let mut on = PacketCollector::new("host", true, PathBuf::from("x.etl"));
        assert!(matches!(
            on.start_capture(false),
            Err(CollectorError::PermissionDenied(_))
        ));
        assert!(!on.is_capturing());
    }

    #[test]
    fn poll_never_starts_capture() {
        let mut c = PacketCollector::new("host", true, PathBuf::from("x.etl"));
        assert!(c.poll().unwrap().is_empty());
        assert!(!c.is_capturing());
    }
}
