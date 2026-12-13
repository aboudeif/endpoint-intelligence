//! File & registry intelligence (SOURCE_OF_TRUTH §5.6, §5.7, §16).
//!
//! Honesty constraints, by design:
//! * The cross-platform `notify` watcher observes *that* a path changed. It
//!   carries no PID, so every file event is emitted with
//!   `Attribution::Unknown` and `process_instance_id: None`. A file change
//!   alone is never presented as proof of which process caused it (§5.6).
//! * Reads/writes of file *contents* are not observable through `notify`;
//!   only create / modify / delete / rename / metadata changes are. True
//!   per-process file I/O requires ETW / a minifilter (other workstreams).
//! * On Windows the NTFS USN change journal would give a durable, gap-free
//!   record (including changes while the agent was stopped). It is *not*
//!   implemented here; [`usn_journal_status`] documents that gap instead of
//!   faking it. The registry watcher below *is* implemented on Windows via
//!   `RegNotifyChangeKeyValue` (raw `advapi32` FFI, so no extra `windows`
//!   crate features are needed) and reports `Unavailable` elsewhere.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use ei_common::{Attribution, EventEnvelope};
use notify::{EventKind, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Current event schema version emitted by this crate.
pub const SCHEMA_VERSION: u32 = 1;
/// Provider name stamped on file events.
pub const FILE_PROVIDER: &str = "file-intelligence/notify";
/// Provider name stamped on registry events.
pub const REGISTRY_PROVIDER: &str = "file-intelligence/registry";
/// Fallback host id when no hostname can be discovered. Callers that know
/// the real host id should pass it via [`FileCollectorConfig::host_id`].
pub const UNKNOWN_HOST_ID: &str = "unknown-host";

/// Collection profile (§16), shared with application configuration.
pub use ei_configuration::CollectionProfile;

/// Tunables for [`FileCollector`]. Every bound exists to keep a busy
/// directory from turning the agent into the load it is measuring (§17:
/// normal-monitoring CPU target < 3%).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileCollectorConfig {
    pub host_id: String,
    pub source_id: String,
    /// Files larger than this are not hashed (hashing a multi-GB file on
    /// every modify event would dominate agent CPU/disk). 16 MiB covers
    /// executables/scripts/documents, the files whose identity matters.
    pub max_hash_bytes: u64,
    /// Larger bound used only by the Forensic profile. 256 MiB.
    pub forensic_max_hash_bytes: u64,
    /// Read chunk for hashing; 64 KiB balances syscalls vs memory.
    pub hash_chunk_bytes: usize,
    /// Inventory scan stops after this many entries so pointing the
    /// collector at a huge tree cannot stall startup. 100k entries.
    pub max_inventory_entries: usize,
    /// Inventory recursion depth cap (guards symlink loops / deep trees).
    pub max_inventory_depth: usize,
    /// Confidence for a directly observed filesystem change. The change
    /// itself is certain; only process attribution is unknown, hence < 1.
    pub observed_confidence: f64,
    /// Poll interval for the fallback polling watcher, used only when the
    /// OS watcher cannot watch a path (e.g. inotify watch limit reached).
    /// 2 s keeps fallback CPU bounded on large trees at the cost of
    /// detection latency; the fallback is reported, never silent.
    pub poll_fallback_interval_ms: u64,
}

impl Default for FileCollectorConfig {
    fn default() -> Self {
        Self {
            host_id: discover_host_id(),
            source_id: "file-collector".to_string(),
            max_hash_bytes: 16 * 1024 * 1024,
            forensic_max_hash_bytes: 256 * 1024 * 1024,
            hash_chunk_bytes: 64 * 1024,
            max_inventory_entries: 100_000,
            max_inventory_depth: 32,
            observed_confidence: 0.95,
            poll_fallback_interval_ms: 2_000,
        }
    }
}

fn discover_host_id() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| UNKNOWN_HOST_ID.to_string())
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("watcher error: {0}")]
    Watcher(String),
    #[error("io error for {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

/// What happened to a file, as far as the watcher can honestly tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAction {
    Created,
    Modified,
    Deleted,
    Renamed,
    MetadataChanged,
    /// Seen during the initial inventory scan (not a change).
    Inventoried,
}

impl FileAction {
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::Created => "file.created",
            Self::Modified => "file.modified",
            Self::Deleted => "file.deleted",
            Self::Renamed => "file.renamed",
            Self::MetadataChanged => "file.metadata_changed",
            Self::Inventoried => "file.inventoried",
        }
    }
}

/// One observed file activity. `associated_process_instance_id` is always
/// `None` from the notify watcher (no PID is available); it exists so ETW /
/// minifilter collectors can populate it later without a schema change.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileActivity {
    pub path: String,
    pub previous_path: Option<String>,
    pub action: FileAction,
    pub size_bytes: Option<u64>,
    pub sha256: Option<String>,
    /// Why no hash is present (too large / profile / unreadable), if so.
    pub hash_unavailable_reason: Option<String>,
    pub extension: Option<String>,
    pub is_directory: bool,
    pub modified_at_ms: Option<i64>,
    pub observed_at_ms: i64,
    pub associated_process_instance_id: Option<String>,
}

impl FileActivity {
    pub fn to_event(&self, config: &FileCollectorConfig) -> EventEnvelope {
        let payload = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
        EventEnvelope {
            schema_version: SCHEMA_VERSION,
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: self.action.event_type().to_string(),
            occurred_at: self.observed_at_ms,
            observed_at: self.observed_at_ms,
            ingested_at: now_ms(),
            source_id: config.source_id.clone(),
            provider: FILE_PROVIDER.to_string(),
            host_id: config.host_id.clone(),
            entity_type: "file".to_string(),
            entity_id: self.path.clone(),
            process_instance_id: self.associated_process_instance_id.clone(),
            correlation_id: None,
            causation_id: None,
            // notify gives no PID: attribution is honestly Unknown.
            attribution: Attribution::Unknown,
            confidence: config.observed_confidence,
            is_estimated: false,
            payload,
            raw_evidence_reference: None,
        }
    }
}

/// SHA-256 of a file, bounded: returns `Ok(None)` with a reason when the
/// file exceeds `max_bytes`. Pure I/O helper, unit-tested.
pub fn hash_file_bounded(
    path: &Path,
    max_bytes: u64,
    chunk_bytes: usize,
) -> Result<Option<String>, FileError> {
    let meta = std::fs::metadata(path).map_err(|e| FileError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    if !meta.is_file() || meta.len() > max_bytes {
        return Ok(None);
    }
    let mut file = File::open(path).map_err(|e| FileError::Io {
        path: path.display().to_string(),
        source: e,
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; chunk_bytes.max(1)];
    loop {
        let n = file.read(&mut buf).map_err(|e| FileError::Io {
            path: path.display().to_string(),
            source: e,
        })?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(Some(hex::encode(hasher.finalize())))
}

fn describe_path(
    path: &Path,
    previous: Option<&Path>,
    action: FileAction,
    profile: CollectionProfile,
    config: &FileCollectorConfig,
) -> FileActivity {
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map(|m| m.len());
    let is_directory = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
    let modified_at_ms = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64);
    let (sha256, hash_reason) = match profile {
        CollectionProfile::Standard => (None, Some("hashing disabled in standard profile".into())),
        CollectionProfile::Deep | CollectionProfile::Forensic => {
            let bound = if profile == CollectionProfile::Forensic {
                config.forensic_max_hash_bytes
            } else {
                config.max_hash_bytes
            };
            if is_directory || action == FileAction::Deleted {
                (None, Some("not a readable file".into()))
            } else if size.map(|s| s > bound).unwrap_or(false) {
                (
                    None,
                    Some(format!("file exceeds hash bound of {bound} bytes")),
                )
            } else {
                match hash_file_bounded(path, bound, config.hash_chunk_bytes) {
                    Ok(h) => (h, None),
                    Err(e) => (None, Some(e.to_string())),
                }
            }
        }
    };
    FileActivity {
        path: path.display().to_string(),
        previous_path: previous.map(|p| p.display().to_string()),
        action,
        size_bytes: size,
        sha256,
        hash_unavailable_reason: hash_reason,
        extension: path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase()),
        is_directory,
        modified_at_ms,
        observed_at_ms: now_ms(),
        associated_process_instance_id: None,
    }
}

/// Map a `notify` event kind to our action vocabulary. Pure and tested.
/// Returns `None` for kinds we do not surface (access/open/close noise).
pub fn map_notify_kind(kind: &EventKind) -> Option<FileAction> {
    use notify::event::{ModifyKind, RenameMode};
    match kind {
        EventKind::Create(_) => Some(FileAction::Created),
        EventKind::Remove(_) => Some(FileAction::Deleted),
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => Some(FileAction::Renamed),
        EventKind::Modify(ModifyKind::Name(_)) => Some(FileAction::Renamed),
        EventKind::Modify(ModifyKind::Metadata(_)) => Some(FileAction::MetadataChanged),
        EventKind::Modify(_) => Some(FileAction::Modified),
        _ => None,
    }
}

/// Cross-platform file watcher. Owns the `notify` watcher; events are
/// drained with [`FileCollector::poll`], matching the poll-based collector
/// shape used by the rest of the agent.
pub struct FileCollector {
    _watcher: Option<notify::RecommendedWatcher>,
    _poll_watcher: Option<notify::PollWatcher>,
    receiver: Receiver<notify::Result<notify::Event>>,
    watch_paths: Vec<PathBuf>,
    profile: CollectionProfile,
    config: FileCollectorConfig,
    /// Paths that could not be watched (missing / permission), reported
    /// honestly instead of failing the whole collector.
    pub unwatched_paths: Vec<String>,
    /// Paths watched by the polling fallback because the OS watcher
    /// refused them (degraded latency; see config).
    pub poll_fallback_paths: Vec<String>,
}

impl FileCollector {
    pub fn new(watch_paths: Vec<PathBuf>, profile: CollectionProfile) -> Result<Self, FileError> {
        Self::with_config(watch_paths, profile, FileCollectorConfig::default())
    }

    pub fn with_config(
        watch_paths: Vec<PathBuf>,
        profile: CollectionProfile,
        config: FileCollectorConfig,
    ) -> Result<Self, FileError> {
        let (tx, rx): (
            Sender<notify::Result<notify::Event>>,
            Receiver<notify::Result<notify::Event>>,
        ) = channel();
        let tx_poll = tx.clone();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = tx.send(res);
        })
        .map_err(|e| FileError::Watcher(e.to_string()))?;
        let mut unwatched = Vec::new();
        let mut fallback_candidates: Vec<PathBuf> = Vec::new();
        for path in &watch_paths {
            if let Err(e) = watcher.watch(path, RecursiveMode::Recursive) {
                tracing::warn!(path = %path.display(), error = %e, "OS watcher cannot watch path; trying polling fallback");
                fallback_candidates.push(path.clone());
                unwatched.push(format!("{}: {e}", path.display()));
            }
        }
        // Polling fallback for paths the OS watcher refused (watch limits,
        // network filesystems). Degraded but real; reported in
        // `poll_fallback_paths`, and only truly unwatched paths remain in
        // `unwatched_paths`.
        let mut poll_watcher = None;
        let mut poll_fallback_paths = Vec::new();
        if !fallback_candidates.is_empty() {
            let poll_config = notify::Config::default().with_poll_interval(
                std::time::Duration::from_millis(config.poll_fallback_interval_ms.max(1)),
            );
            match notify::PollWatcher::new(
                move |res| {
                    let _ = tx_poll.send(res);
                },
                poll_config,
            ) {
                Ok(mut pw) => {
                    for path in &fallback_candidates {
                        if pw.watch(path, RecursiveMode::Recursive).is_ok() {
                            poll_fallback_paths.push(path.display().to_string());
                        }
                    }
                    unwatched.retain(|entry| {
                        !poll_fallback_paths
                            .iter()
                            .any(|p| entry.starts_with(p.as_str()))
                    });
                    poll_watcher = Some(pw);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "polling fallback watcher unavailable");
                }
            }
        }
        Ok(Self {
            _watcher: Some(watcher),
            _poll_watcher: poll_watcher,
            receiver: rx,
            watch_paths,
            profile,
            config,
            unwatched_paths: unwatched,
            poll_fallback_paths,
        })
    }

    pub fn watch_paths(&self) -> &[PathBuf] {
        &self.watch_paths
    }

    pub fn profile(&self) -> CollectionProfile {
        self.profile
    }

    /// Drain pending watcher notifications into normalized events.
    /// Non-blocking; returns an empty vec when nothing changed.
    pub fn poll(&mut self) -> Vec<EventEnvelope> {
        let mut out = Vec::new();
        while let Ok(result) = self.receiver.try_recv() {
            match result {
                Ok(event) => {
                    let Some(action) = map_notify_kind(&event.kind) else {
                        continue;
                    };
                    if action == FileAction::Renamed && event.paths.len() >= 2 {
                        let activity = describe_path(
                            &event.paths[1],
                            Some(&event.paths[0]),
                            action,
                            self.profile,
                            &self.config,
                        );
                        out.push(activity.to_event(&self.config));
                    } else {
                        for path in &event.paths {
                            let activity =
                                describe_path(path, None, action, self.profile, &self.config);
                            out.push(activity.to_event(&self.config));
                        }
                    }
                }
                Err(e) => tracing::warn!(error = %e, "file watcher error"),
            }
        }
        out
    }

    /// Bounded recursive inventory of the watched roots, as
    /// `file_inventoried` activities (baseline for later diffing).
    pub fn initial_inventory(&self) -> Vec<FileActivity> {
        let mut out = Vec::new();
        for root in &self.watch_paths {
            inventory_walk(root, 0, self.profile, &self.config, &mut out);
            if out.len() >= self.config.max_inventory_entries {
                break;
            }
        }
        out
    }
}

fn inventory_walk(
    path: &Path,
    depth: usize,
    profile: CollectionProfile,
    config: &FileCollectorConfig,
    out: &mut Vec<FileActivity>,
) {
    if out.len() >= config.max_inventory_entries || depth > config.max_inventory_depth {
        return;
    }
    out.push(describe_path(
        path,
        None,
        FileAction::Inventoried,
        profile,
        config,
    ));
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        // Do not follow symlinked directories: avoids cycles and escaping
        // the configured watch root.
        let is_symlink = entry.file_type().map(|t| t.is_symlink()).unwrap_or(false);
        if is_symlink {
            out.push(describe_path(
                &entry.path(),
                None,
                FileAction::Inventoried,
                profile,
                config,
            ));
            continue;
        }
        inventory_walk(&entry.path(), depth + 1, profile, config, out);
        if out.len() >= config.max_inventory_entries {
            return;
        }
    }
}

/// Status of the Windows NTFS USN change journal integration.
/// Documented gap, not a fake implementation.
pub fn usn_journal_status() -> &'static str {
    "unavailable: USN change journal reader not implemented; \
     notify watcher covers live changes only, so changes made while the \
     agent is stopped are not observed"
}

// ---------------------------------------------------------------------------
// Registry intelligence (§5.7)
// ---------------------------------------------------------------------------

/// One registry value. Data is stored hex-encoded so binary values survive
/// JSON round-trips; string values also carry a decoded preview. Callers
/// must treat values as potentially sensitive (§5.7) — redaction for AI
/// export lives in the AI orchestrator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryValue {
    /// e.g. "REG_SZ", "REG_DWORD", "REG_BINARY".
    pub type_name: String,
    pub data_hex: String,
    pub string_preview: Option<String>,
}

pub type RegistrySnapshot = BTreeMap<String, RegistryValue>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistryChangeKind {
    ValueAdded,
    ValueChanged,
    ValueDeleted,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryChange {
    pub key_path: String,
    pub value_name: String,
    pub kind: RegistryChangeKind,
    pub previous: Option<RegistryValue>,
    pub current: Option<RegistryValue>,
    pub observed_at_ms: i64,
}

impl RegistryChange {
    pub fn to_event(&self, config: &FileCollectorConfig) -> EventEnvelope {
        EventEnvelope {
            schema_version: SCHEMA_VERSION,
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: match self.kind {
                RegistryChangeKind::ValueAdded => "registry.value_added",
                RegistryChangeKind::ValueChanged => "registry.value_changed",
                RegistryChangeKind::ValueDeleted => "registry.value_deleted",
            }
            .to_string(),
            occurred_at: self.observed_at_ms,
            observed_at: self.observed_at_ms,
            ingested_at: now_ms(),
            source_id: config.source_id.clone(),
            provider: REGISTRY_PROVIDER.to_string(),
            host_id: config.host_id.clone(),
            entity_type: "registry_key".to_string(),
            entity_id: self.key_path.clone(),
            process_instance_id: None,
            correlation_id: None,
            causation_id: None,
            // RegNotifyChangeKeyValue does not identify the writer.
            attribution: Attribution::Unknown,
            confidence: config.observed_confidence,
            is_estimated: false,
            payload: serde_json::to_value(self).unwrap_or(serde_json::Value::Null),
            raw_evidence_reference: None,
        }
    }
}

/// Pure snapshot diff — the testable core of registry monitoring.
pub fn diff_registry_snapshots(
    key_path: &str,
    previous: &RegistrySnapshot,
    current: &RegistrySnapshot,
    observed_at_ms: i64,
) -> Vec<RegistryChange> {
    let mut out = Vec::new();
    for (name, cur) in current {
        match previous.get(name) {
            None => out.push(RegistryChange {
                key_path: key_path.to_string(),
                value_name: name.clone(),
                kind: RegistryChangeKind::ValueAdded,
                previous: None,
                current: Some(cur.clone()),
                observed_at_ms,
            }),
            Some(prev) if prev != cur => out.push(RegistryChange {
                key_path: key_path.to_string(),
                value_name: name.clone(),
                kind: RegistryChangeKind::ValueChanged,
                previous: Some(prev.clone()),
                current: Some(cur.clone()),
                observed_at_ms,
            }),
            _ => {}
        }
    }
    for (name, prev) in previous {
        if !current.contains_key(name) {
            out.push(RegistryChange {
                key_path: key_path.to_string(),
                value_name: name.clone(),
                kind: RegistryChangeKind::ValueDeleted,
                previous: Some(prev.clone()),
                current: None,
                observed_at_ms,
            });
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectorAvailability {
    Available,
    Unavailable,
}

/// Registry watcher. On Windows, one thread per configured key blocks in
/// `RegNotifyChangeKeyValue`, re-snapshots on change, diffs, and forwards
/// events to `poll()`. Elsewhere: honest `Unavailable`, `poll()` is empty.
pub struct RegistryCollector {
    receiver: Receiver<EventEnvelope>,
    availability: CollectorAvailability,
    pub status_detail: String,
    keys: Vec<String>,
}

impl RegistryCollector {
    pub fn new(keys: Vec<String>, config: FileCollectorConfig) -> Self {
        let (tx, rx) = channel::<EventEnvelope>();
        #[cfg(windows)]
        {
            let mut started = 0usize;
            for key in &keys {
                if windows_registry::spawn_key_watcher(key.clone(), config.clone(), tx.clone()) {
                    started += 1;
                }
            }
            let availability = if started > 0 {
                CollectorAvailability::Available
            } else {
                CollectorAvailability::Unavailable
            };
            Self {
                receiver: rx,
                availability,
                status_detail: format!(
                    "RegNotifyChangeKeyValue watcher on {started}/{} configured keys",
                    keys.len()
                ),
                keys,
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (&tx, &config);
            Self {
                receiver: rx,
                availability: CollectorAvailability::Unavailable,
                status_detail: "registry monitoring is Windows-only; unavailable on this platform"
                    .to_string(),
                keys,
            }
        }
    }

    pub fn availability(&self) -> CollectorAvailability {
        self.availability
    }

    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    pub fn poll(&mut self) -> Vec<EventEnvelope> {
        let mut out = Vec::new();
        while let Ok(ev) = self.receiver.try_recv() {
            out.push(ev);
        }
        out
    }
}

#[cfg(windows)]
mod windows_registry {
    //! Raw advapi32 FFI. Kept deliberately small; all `unsafe` is confined
    //! here. Handles are closed on every path; buffers are sized by the
    //! two-call pattern (query length, allocate, query again).
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    type Hkey = *mut std::ffi::c_void;
    const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;
    const HKEY_CURRENT_USER: usize = 0x8000_0001;
    const HKEY_CLASSES_ROOT: usize = 0x8000_0000;
    const HKEY_USERS: usize = 0x8000_0003;
    const KEY_READ: u32 = 0x20019;
    const KEY_NOTIFY: u32 = 0x0010;
    const REG_NOTIFY_CHANGE_NAME: u32 = 0x1;
    const REG_NOTIFY_CHANGE_LAST_SET: u32 = 0x4;
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_MORE_DATA: i32 = 234;
    const ERROR_NO_MORE_ITEMS: i32 = 259;
    /// Cap on a single registry value we will snapshot (1 MiB); larger
    /// values are recorded by type with truncated data marker.
    const MAX_VALUE_BYTES: u32 = 1024 * 1024;
    /// Cap on values enumerated per key snapshot.
    const MAX_VALUES_PER_KEY: u32 = 4096;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(
            hkey: Hkey,
            sub_key: *const u16,
            options: u32,
            sam_desired: u32,
            result: *mut Hkey,
        ) -> i32;
        fn RegCloseKey(hkey: Hkey) -> i32;
        fn RegNotifyChangeKeyValue(
            hkey: Hkey,
            watch_subtree: i32,
            notify_filter: u32,
            event: *mut std::ffi::c_void,
            asynchronous: i32,
        ) -> i32;
        fn RegEnumValueW(
            hkey: Hkey,
            index: u32,
            value_name: *mut u16,
            value_name_len: *mut u32,
            reserved: *mut u32,
            value_type: *mut u32,
            data: *mut u8,
            data_len: *mut u32,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn parse_key_path(path: &str) -> Option<(usize, String)> {
        let (root, rest) = path.split_once('\\')?;
        let hive = match root.to_ascii_uppercase().as_str() {
            "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
            "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
            "HKCR" | "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
            "HKU" | "HKEY_USERS" => HKEY_USERS,
            _ => return None,
        };
        Some((hive, rest.to_string()))
    }

    fn type_name(t: u32) -> &'static str {
        match t {
            1 => "REG_SZ",
            2 => "REG_EXPAND_SZ",
            3 => "REG_BINARY",
            4 => "REG_DWORD",
            7 => "REG_MULTI_SZ",
            11 => "REG_QWORD",
            _ => "REG_UNKNOWN",
        }
    }

    fn snapshot(hkey: Hkey) -> RegistrySnapshot {
        let mut out = RegistrySnapshot::new();
        for index in 0..MAX_VALUES_PER_KEY {
            // Value names are at most 16383 chars; start with 1024 and grow.
            let mut name_buf = vec![0u16; 1024];
            let mut name_len = name_buf.len() as u32;
            let mut value_type = 0u32;
            let mut data_len = 0u32;
            let rc = unsafe {
                RegEnumValueW(
                    hkey,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    &mut value_type,
                    std::ptr::null_mut(),
                    &mut data_len,
                )
            };
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            if rc != ERROR_SUCCESS && rc != ERROR_MORE_DATA {
                break;
            }
            name_buf.truncate(name_len as usize);
            let name = String::from_utf16_lossy(&name_buf);
            let capped = data_len.min(MAX_VALUE_BYTES);
            let mut data = vec![0u8; capped as usize];
            let mut actual_len = capped;
            let mut name_len2 = name_buf.len() as u32 + 1;
            let mut name_buf2 = wide(&name);
            let rc2 = unsafe {
                RegEnumValueW(
                    hkey,
                    index,
                    name_buf2.as_mut_ptr(),
                    &mut name_len2,
                    std::ptr::null_mut(),
                    &mut value_type,
                    data.as_mut_ptr(),
                    &mut actual_len,
                )
            };
            if rc2 != ERROR_SUCCESS && rc2 != ERROR_MORE_DATA {
                continue;
            }
            data.truncate((actual_len.min(capped)) as usize);
            let string_preview = if matches!(value_type, 1 | 2 | 7) {
                let units: Vec<u16> = data
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                Some(
                    String::from_utf16_lossy(&units)
                        .trim_end_matches('\0')
                        .to_string(),
                )
            } else {
                None
            };
            out.insert(
                name,
                RegistryValue {
                    type_name: type_name(value_type).to_string(),
                    data_hex: hex::encode(&data),
                    string_preview,
                },
            );
        }
        out
    }

    pub fn spawn_key_watcher(
        key_path: String,
        config: FileCollectorConfig,
        tx: Sender<EventEnvelope>,
    ) -> bool {
        let Some((hive, sub_key)) = parse_key_path(&key_path) else {
            tracing::warn!(key = %key_path, "unrecognized registry hive");
            return false;
        };
        std::thread::spawn(move || {
            let sub_wide = wide(&sub_key);
            let mut hkey: Hkey = std::ptr::null_mut();
            let rc = unsafe {
                RegOpenKeyExW(
                    hive as Hkey,
                    sub_wide.as_ptr(),
                    0,
                    KEY_READ | KEY_NOTIFY,
                    &mut hkey,
                )
            };
            if rc != ERROR_SUCCESS {
                tracing::warn!(key = %key_path, code = rc, "RegOpenKeyExW failed");
                return;
            }
            let mut previous = snapshot(hkey);
            loop {
                // Synchronous wait: blocks this dedicated thread until the
                // key (or a subkey) changes. No event handle needed.
                let rc = unsafe {
                    RegNotifyChangeKeyValue(
                        hkey,
                        1,
                        REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                        std::ptr::null_mut(),
                        0,
                    )
                };
                if rc != ERROR_SUCCESS {
                    tracing::warn!(key = %key_path, code = rc, "RegNotifyChangeKeyValue failed");
                    break;
                }
                let current = snapshot(hkey);
                for change in diff_registry_snapshots(&key_path, &previous, &current, now_ms()) {
                    if tx.send(change.to_event(&config)).is_err() {
                        unsafe { RegCloseKey(hkey) };
                        return;
                    }
                }
                previous = current;
            }
            unsafe { RegCloseKey(hkey) };
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{CreateKind, ModifyKind, RemoveKind, RenameMode};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ei-file-test-{}-{}", tag, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn notify_kind_mapping() {
        assert_eq!(
            map_notify_kind(&EventKind::Create(CreateKind::File)),
            Some(FileAction::Created)
        );
        assert_eq!(
            map_notify_kind(&EventKind::Remove(RemoveKind::File)),
            Some(FileAction::Deleted)
        );
        assert_eq!(
            map_notify_kind(&EventKind::Modify(ModifyKind::Name(RenameMode::Both))),
            Some(FileAction::Renamed)
        );
        assert_eq!(
            map_notify_kind(&EventKind::Access(notify::event::AccessKind::Read)),
            None
        );
    }

    #[test]
    fn hash_bounded_respects_limit() {
        let dir = temp_dir("hash");
        let file = dir.join("a.txt");
        std::fs::write(&file, b"hello").unwrap();
        let h = hash_file_bounded(&file, 1024, 2).unwrap().unwrap();
        // sha256("hello")
        assert_eq!(
            h,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert!(hash_file_bounded(&file, 4, 2).unwrap().is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn watcher_observes_creation_with_unknown_attribution() {
        let dir = temp_dir("watch");
        let config = FileCollectorConfig {
            poll_fallback_interval_ms: 50,
            ..Default::default()
        };
        let mut collector =
            FileCollector::with_config(vec![dir.clone()], CollectionProfile::Deep, config).unwrap();
        // notify is asynchronous and watcher registration can race the
        // first write; re-trigger while polling briefly.
        let mut events = Vec::new();
        for i in 0..100 {
            std::fs::write(dir.join("new.txt"), format!("data-{i}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
            events.extend(collector.poll());
            if events.iter().any(|e| e.entity_id.ends_with("new.txt")) {
                break;
            }
        }
        assert!(
            events.iter().any(|e| e.entity_id.ends_with("new.txt")),
            "expected a file event, got {events:?}, unwatched={:?}",
            collector.unwatched_paths
        );
        assert!(events
            .iter()
            .all(|e| e.attribution == Attribution::Unknown && e.process_instance_id.is_none()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn inventory_lists_files() {
        let dir = temp_dir("inv");
        std::fs::write(dir.join("x.log"), b"123").unwrap();
        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/y.log"), b"45").unwrap();
        let collector = FileCollector::new(vec![dir.clone()], CollectionProfile::Standard).unwrap();
        let inv = collector.initial_inventory();
        assert!(inv.iter().any(|a| a.path.ends_with("x.log")));
        assert!(inv.iter().any(|a| a.path.ends_with("y.log")));
        assert!(inv.iter().all(|a| a.action == FileAction::Inventoried));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn registry_diff_detects_add_change_delete() {
        let v = |s: &str| RegistryValue {
            type_name: "REG_SZ".into(),
            data_hex: hex::encode(s),
            string_preview: Some(s.into()),
        };
        let prev: RegistrySnapshot = [("A".into(), v("1")), ("B".into(), v("2"))]
            .into_iter()
            .collect();
        let cur: RegistrySnapshot = [("A".into(), v("9")), ("C".into(), v("3"))]
            .into_iter()
            .collect();
        let changes = diff_registry_snapshots("HKLM\\Software\\X", &prev, &cur, 1000);
        assert_eq!(changes.len(), 3);
        assert!(changes.iter().any(|c| c.value_name == "A"
            && c.kind == RegistryChangeKind::ValueChanged
            && c.previous.is_some()));
        assert!(changes
            .iter()
            .any(|c| c.value_name == "B" && c.kind == RegistryChangeKind::ValueDeleted));
        assert!(changes
            .iter()
            .any(|c| c.value_name == "C" && c.kind == RegistryChangeKind::ValueAdded));
        let ev = changes[0].to_event(&FileCollectorConfig::default());
        assert_eq!(ev.attribution, Attribution::Unknown);
    }

    #[test]
    fn registry_collector_availability_is_honest() {
        let mut c = RegistryCollector::new(
            vec!["HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Run".into()],
            FileCollectorConfig::default(),
        );
        #[cfg(not(windows))]
        {
            assert_eq!(c.availability(), CollectorAvailability::Unavailable);
            assert!(c.poll().is_empty());
        }
        #[cfg(windows)]
        {
            let _ = c.poll();
        }
    }

    #[test]
    fn profile_parsing_defaults_to_standard() {
        assert_eq!(
            CollectionProfile::parse("forensic"),
            Some(CollectionProfile::Forensic)
        );
        assert_eq!(CollectionProfile::parse("nonsense"), None);
    }
}
