//! Process intelligence (plan §5.1–§5.5, §6.6).
//!
//! Windows: Toolhelp32 enumeration enriched per process (image path, times,
//! memory, I/O counters, session, user, integrity, architecture, image hash,
//! Authenticode signer). Other platforms: [`CollectorError::Unavailable`] —
//! never fabricated process data. Pure logic (CPU/rate deltas, snapshot
//! diffing, bounded hashing) is platform-independent and unit-tested.
//!
//! Known limitations (documented, not hidden):
//! - Command line / working directory need PEB reads (or ETW/Sysmon); the
//!   snapshot leaves them `None` rather than guessing.
//! - Protected processes may deny `OpenProcess`; those rows keep the
//!   Toolhelp32 facts and leave enriched fields `None`.
//! - `instance_id` here is the provisional `pid:{pid}@{started_at}` key;
//!   entity resolution in ingestion owns the durable identity (PID-reuse
//!   safety comes from pairing PID with start time).

use ei_common::{Attribution, EventEnvelope, ProcessInstance};
use ei_telemetry::{
    make_event, Collector, CollectorError, CollectorResult, EventDraft, HealthTracker,
    CONFIDENCE_SNAPSHOT_DIFF,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::path::Path;

pub const SOURCE_ID: &str = "process.toolhelp";
pub const PROVIDER: &str = "Toolhelp32+Win32";
pub const EVENT_PROCESS_STARTED: &str = "process.created";
pub const EVENT_PROCESS_EXITED: &str = "process.exited";

/// Upper bound for hashing an executable image. Images larger than this are
/// reported with `image_hash: None` instead of stalling a poll cycle on a
/// multi-gigabyte binary; 256 MiB covers effectively all signed executables.
pub const MAX_IMAGE_HASH_BYTES: u64 = 256 * 1024 * 1024;
/// Read chunk for streaming hashes (bounds memory regardless of image size).
pub const HASH_CHUNK_BYTES: usize = 64 * 1024;
/// Bound for the Windows image hash/signer cache. Hashing and Authenticode
/// lookup are per-file identity work, not per-poll work: alpha.2 repeated
/// them for every process every second while holding the runtime lock,
/// starving IPC queries and feeding the desktop reconnect burst.
pub const MAX_IMAGE_IDENTITY_CACHE_ENTRIES: usize = 4_096;

/// One observed process at one instant. Raw counters (`cpu_time_ms`,
/// `io_*_bytes`) are kept so the collector can derive rates between polls;
/// derived rates live on [`ProcessInstance`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProcessSnapshot {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub path: Option<String>,
    pub command_line: Option<String>,
    pub user: Option<String>,
    pub session_id: Option<u32>,
    pub integrity: Option<String>,
    pub architecture: Option<String>,
    pub image_hash: Option<String>,
    pub signer: Option<String>,
    /// Epoch ms; 0 when the OS denied the query (identity then degrades to
    /// PID-only and attribution is marked accordingly by consumers).
    pub started_at: i64,
    pub cpu_time_ms: u64,
    pub memory_bytes: u64,
    pub io_read_bytes: u64,
    pub io_write_bytes: u64,
    pub thread_count: u32,
    pub status: String,
}

impl ProcessSnapshot {
    /// Provisional instance key: PID + start time (PID-reuse safe when the
    /// start time was readable).
    pub fn instance_id(&self) -> String {
        format!("pid:{}@{}", self.pid, self.started_at)
    }
    fn key(&self) -> (u32, i64) {
        (self.pid, self.started_at)
    }
}

/// CPU utilisation between two cumulative CPU-time readings.
/// `logical_cpus` normalises to the usual 0–100 % of total capacity;
/// returns 0 for a non-positive interval instead of dividing by zero.
pub fn cpu_percent(prev_cpu_ms: u64, curr_cpu_ms: u64, elapsed_ms: i64, logical_cpus: u32) -> f64 {
    if elapsed_ms <= 0 || logical_cpus == 0 {
        return 0.0;
    }
    let used = curr_cpu_ms.saturating_sub(prev_cpu_ms) as f64;
    let capacity = elapsed_ms as f64 * logical_cpus as f64;
    (used / capacity * 100.0).clamp(0.0, 100.0)
}

/// Per-second rate between two cumulative byte counters.
pub fn rate_bps(prev_bytes: u64, curr_bytes: u64, elapsed_ms: i64) -> f64 {
    if elapsed_ms <= 0 {
        return 0.0;
    }
    curr_bytes.saturating_sub(prev_bytes) as f64 * 1000.0 / elapsed_ms as f64
}

/// SHA-256 of a file, streamed and size-bounded. `Ok(None)` when the file is
/// larger than `max_bytes` (a stated limitation, not an error).
pub fn sha256_file_bounded(path: &Path, max_bytes: u64) -> CollectorResult<Option<String>> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let meta = std::fs::metadata(path)
        .map_err(|e| CollectorError::failed(format!("stat {}: {e}", path.display())))?;
    if meta.len() > max_bytes {
        return Ok(None);
    }
    let mut file = std::fs::File::open(path)
        .map_err(|e| CollectorError::failed(format!("open {}: {e}", path.display())))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_CHUNK_BYTES];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| CollectorError::failed(format!("read {}: {e}", path.display())))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(Some(hex::encode(hasher.finalize())))
}

/// Integrity level name from the mandatory-label RID (Win32 `SECURITY_MANDATORY_*_RID`).
pub fn integrity_name(rid: u32) -> &'static str {
    // Values are the documented SECURITY_MANDATORY_*_RID constants.
    match rid {
        0x0000 => "untrusted",
        0x1000 => "low",
        0x2000 => "medium",
        0x2100 => "medium_plus",
        0x3000 => "high",
        0x4000 => "system",
        0x5000 => "protected",
        _ => "unknown",
    }
}

fn snapshot_payload(s: &ProcessSnapshot) -> serde_json::Value {
    json!({
        "pid": s.pid,
        "parent_pid": s.parent_pid,
        "name": s.name,
        "path": s.path,
        "command_line": s.command_line,
        "user": s.user,
        "session_id": s.session_id,
        "integrity": s.integrity,
        "architecture": s.architecture,
        "image_hash": s.image_hash,
        "signer": s.signer,
        "started_at": s.started_at,
        "thread_count": s.thread_count,
        "status": s.status,
    })
}

/// Diff two snapshots into started/exited events. The change is observed
/// exactly; its instant inside the poll interval is estimated, so events
/// carry snapshot-diff confidence and `is_estimated: true` for exits whose
/// real exit time is unknown (plan §2.4 evidence separation).
pub fn diff_snapshots(
    prev: &[ProcessSnapshot],
    curr: &[ProcessSnapshot],
    host_id: &str,
    observed_at: i64,
) -> Vec<EventEnvelope> {
    let prev_keys: HashMap<(u32, i64), &ProcessSnapshot> =
        prev.iter().map(|s| (s.key(), s)).collect();
    let curr_keys: HashMap<(u32, i64), &ProcessSnapshot> =
        curr.iter().map(|s| (s.key(), s)).collect();
    let mut events = Vec::new();
    for s in curr {
        if !prev_keys.contains_key(&s.key()) {
            let occurred = if s.started_at > 0 {
                s.started_at
            } else {
                observed_at
            };
            let mut draft = EventDraft::new(
                EVENT_PROCESS_STARTED,
                occurred,
                observed_at,
                "process_instance",
                s.instance_id(),
                snapshot_payload(s),
            );
            draft.process_instance_id = Some(s.instance_id());
            draft.attribution = Attribution::Exact;
            draft.confidence = CONFIDENCE_SNAPSHOT_DIFF;
            draft.is_estimated = s.started_at == 0;
            events.push(make_event(SOURCE_ID, PROVIDER, host_id, draft));
        }
    }
    for s in prev {
        if !curr_keys.contains_key(&s.key()) {
            let mut draft = EventDraft::new(
                EVENT_PROCESS_EXITED,
                observed_at,
                observed_at,
                "process_instance",
                s.instance_id(),
                snapshot_payload(s),
            );
            draft.process_instance_id = Some(s.instance_id());
            draft.attribution = Attribution::Exact;
            draft.confidence = CONFIDENCE_SNAPSHOT_DIFF;
            // Exit happened somewhere inside the poll interval.
            draft.is_estimated = true;
            events.push(make_event(SOURCE_ID, PROVIDER, host_id, draft));
        }
    }
    events
}

/// Convert a snapshot plus derived rates into the shared instance record.
pub fn to_instance(
    s: &ProcessSnapshot,
    prev: Option<&ProcessSnapshot>,
    elapsed_ms: i64,
    logical_cpus: u32,
) -> ProcessInstance {
    let (cpu, disk_r, disk_w) = match prev {
        Some(p) => (
            cpu_percent(p.cpu_time_ms, s.cpu_time_ms, elapsed_ms, logical_cpus),
            rate_bps(p.io_read_bytes, s.io_read_bytes, elapsed_ms),
            rate_bps(p.io_write_bytes, s.io_write_bytes, elapsed_ms),
        ),
        None => (0.0, 0.0, 0.0),
    };
    ProcessInstance {
        instance_id: s.instance_id(),
        pid: s.pid,
        parent_instance_id: None, // resolved by ingestion entity resolution
        parent_pid: s.parent_pid,
        name: s.name.clone(),
        path: s.path.clone(),
        command_line: s.command_line.clone(),
        user: s.user.clone(),
        session_id: s.session_id,
        integrity: s.integrity.clone(),
        architecture: s.architecture.clone(),
        image_hash: s.image_hash.clone(),
        signer: s.signer.clone(),
        started_at: s.started_at,
        exited_at: None,
        exit_status: None,
        cpu_percent: cpu,
        memory_bytes: s.memory_bytes,
        disk_read_bps: disk_r as u64,
        disk_write_bps: disk_w as u64,
        // Per-process network rates need ETW/WFP flow data; snapshot sources
        // cannot attribute bytes honestly, so they stay 0 with the
        // limitation documented rather than estimated silently.
        net_rx_bps: 0,
        net_tx_bps: 0,
        thread_count: s.thread_count,
        status: s.status.clone(),
    }
}

/// Enumerate processes now. Windows implementation in `windows_impl`;
/// elsewhere an honest `Unavailable`.
pub fn snapshot_processes() -> CollectorResult<Vec<ProcessSnapshot>> {
    #[cfg(windows)]
    {
        windows_impl::snapshot_processes()
    }
    #[cfg(not(windows))]
    {
        Err(CollectorError::unavailable(
            "process snapshot requires Windows Toolhelp32; this platform has no process collector",
        ))
    }
}

/// Polling collector: keeps the previous snapshot for diffing and rates, and
/// exposes the latest instances for the runtime's topology query.
pub struct ProcessCollector {
    host_id: String,
    health: HealthTracker,
    prev: Vec<ProcessSnapshot>,
    prev_at: i64,
    latest: Vec<ProcessInstance>,
    logical_cpus: u32,
    first_poll: bool,
}

impl ProcessCollector {
    pub fn new(host_id: impl Into<String>) -> Self {
        Self {
            host_id: host_id.into(),
            health: HealthTracker::new(SOURCE_ID),
            prev: Vec::new(),
            prev_at: 0,
            latest: Vec::new(),
            logical_cpus: std::thread::available_parallelism()
                .map(|n| n.get() as u32)
                .unwrap_or(1),
            first_poll: true,
        }
    }

    pub fn latest_instances(&self) -> &[ProcessInstance] {
        &self.latest
    }

    /// Feed an externally obtained snapshot (used by tests and by the ETW
    /// collector's reconciliation); returns lifecycle events.
    pub fn ingest_snapshot(
        &mut self,
        curr: Vec<ProcessSnapshot>,
        observed_at: i64,
    ) -> Vec<EventEnvelope> {
        let elapsed = observed_at - self.prev_at;
        let prev_by_key: HashMap<(u32, i64), &ProcessSnapshot> =
            self.prev.iter().map(|s| (s.key(), s)).collect();
        self.latest = curr
            .iter()
            .map(|s| {
                to_instance(
                    s,
                    prev_by_key.get(&s.key()).copied(),
                    elapsed,
                    self.logical_cpus,
                )
            })
            .collect();
        // The first snapshot establishes the baseline; emitting a "started"
        // event for every pre-existing process would fabricate start times.
        let events = if self.first_poll {
            Vec::new()
        } else {
            diff_snapshots(&self.prev, &curr, &self.host_id, observed_at)
        };
        self.first_poll = false;
        self.prev = curr;
        self.prev_at = observed_at;
        events
    }
}

impl Collector for ProcessCollector {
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
        match snapshot_processes() {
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
#[cfg(windows)]
pub use windows_impl::signer_of_file;

#[cfg(not(windows))]
/// Signer extraction is Windows Authenticode; unavailable elsewhere.
pub fn signer_of_file(_path: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(pid: u32, started_at: i64) -> ProcessSnapshot {
        ProcessSnapshot {
            pid,
            parent_pid: Some(4),
            name: format!("p{pid}.exe"),
            path: Some(format!(r"C:\Apps\p{pid}.exe")),
            command_line: None,
            user: None,
            session_id: Some(1),
            integrity: Some("medium".into()),
            architecture: Some("x64".into()),
            image_hash: None,
            signer: None,
            started_at,
            cpu_time_ms: 0,
            memory_bytes: 1024,
            io_read_bytes: 0,
            io_write_bytes: 0,
            thread_count: 3,
            status: "running".into(),
        }
    }

    #[test]
    fn cpu_percent_math() {
        // 500 ms CPU in 1000 ms wall on 4 CPUs = 12.5 % of total capacity.
        assert!((cpu_percent(0, 500, 1000, 4) - 12.5).abs() < 1e-9);
        assert_eq!(cpu_percent(0, 500, 0, 4), 0.0);
        assert_eq!(cpu_percent(500, 100, 1000, 4), 0.0); // counter reset
        assert_eq!(cpu_percent(0, 99_999, 1000, 1), 100.0); // clamped
    }

    #[test]
    fn rate_math() {
        assert!((rate_bps(0, 2000, 1000) - 2000.0).abs() < 1e-9);
        assert_eq!(rate_bps(10, 5, 1000), 0.0);
        assert_eq!(rate_bps(0, 5, -1), 0.0);
    }

    #[test]
    fn diff_started_and_exited_pid_reuse() {
        let prev = vec![snap(10, 100), snap(11, 100)];
        // PID 10 reused with a new start time; PID 11 exited; PID 12 new.
        let curr = vec![snap(10, 500), snap(12, 600)];
        let events = diff_snapshots(&prev, &curr, "host", 1000);
        let kinds: Vec<(&str, &str)> = events
            .iter()
            .map(|e| (e.event_type.as_str(), e.entity_id.as_str()))
            .collect();
        assert!(kinds.contains(&(EVENT_PROCESS_STARTED, "pid:10@500")));
        assert!(kinds.contains(&(EVENT_PROCESS_STARTED, "pid:12@600")));
        assert!(kinds.contains(&(EVENT_PROCESS_EXITED, "pid:10@100")));
        assert!(kinds.contains(&(EVENT_PROCESS_EXITED, "pid:11@100")));
        assert_eq!(events.len(), 4);
        let exit = events
            .iter()
            .find(|e| e.event_type == EVENT_PROCESS_EXITED)
            .unwrap();
        assert!(exit.is_estimated);
    }

    #[test]
    fn first_poll_is_baseline_not_fabricated_starts() {
        let mut c = ProcessCollector::new("host");
        let events = c.ingest_snapshot(vec![snap(1, 10), snap(2, 10)], 1000);
        assert!(events.is_empty());
        assert_eq!(c.latest_instances().len(), 2);
        let events = c.ingest_snapshot(vec![snap(1, 10), snap(3, 1500)], 2000);
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn bounded_hash() {
        let dir = std::env::temp_dir().join(format!("ei-proc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("blob.bin");
        std::fs::write(&file, b"abc").unwrap();
        // SHA-256("abc"), the FIPS 180-4 example digest.
        assert_eq!(
            sha256_file_bounded(&file, MAX_IMAGE_HASH_BYTES)
                .unwrap()
                .as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(sha256_file_bounded(&file, 2).unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn integrity_names() {
        assert_eq!(integrity_name(0x2000), "medium");
        assert_eq!(integrity_name(0x4000), "system");
        assert_eq!(integrity_name(0x9999), "unknown");
    }

    #[cfg(not(windows))]
    #[test]
    fn linux_snapshot_is_honest_unavailable() {
        match snapshot_processes() {
            Err(CollectorError::Unavailable(_)) => {}
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }
}
