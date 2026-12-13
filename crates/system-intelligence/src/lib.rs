//! System & services intelligence (SOURCE_OF_TRUTH §5.11, §5.12).
//!
//! Windows: services and drivers are enumerated through the Service Control
//! Manager (`EnumServicesStatusExW` + `QueryServiceConfigW`, raw FFI so no
//! extra crate features are required). State transitions between polls
//! become start/stop events; the first poll emits an inventory snapshot.
//!
//! Honest limits:
//! * Devices, logon sessions, power events and shutdown events are *not*
//!   collected here yet (they need SetupAPI / WTS / event-log subscriptions
//!   owned by other workstreams). [`SystemSnapshot`] reports what is known
//!   and marks the rest `None` / documented, never fabricated.
//! * On non-Windows the collector reports `Unavailable` and `poll()` is
//!   empty; the pure diff logic is still fully tested via injected
//!   snapshots.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use ei_common::{Attribution, EventEnvelope};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
pub const SYSTEM_PROVIDER: &str = "system-intelligence/scm";
pub const UNKNOWN_HOST_ID: &str = "unknown-host";

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemCollectorConfig {
    pub host_id: String,
    pub source_id: String,
    /// Confidence for SCM-reported state: authoritative for state/start
    /// type, but a poll can miss short-lived transitions, hence < 1.
    pub observed_confidence: f64,
    /// Emit a full inventory event per service on the first poll. Disable
    /// for very frequent polling to avoid event floods.
    pub emit_initial_inventory: bool,
}

impl Default for SystemCollectorConfig {
    fn default() -> Self {
        Self {
            host_id: std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_else(|_| UNKNOWN_HOST_ID.to_string()),
            source_id: "system-collector".to_string(),
            observed_confidence: 0.98,
            emit_initial_inventory: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Stopped,
    StartPending,
    StopPending,
    Running,
    ContinuePending,
    PausePending,
    Paused,
    Unknown,
}

impl ServiceState {
    /// Map `SERVICE_STATUS_PROCESS.dwCurrentState` values.
    pub fn from_windows_code(code: u32) -> Self {
        match code {
            1 => Self::Stopped,
            2 => Self::StartPending,
            3 => Self::StopPending,
            4 => Self::Running,
            5 => Self::ContinuePending,
            6 => Self::PausePending,
            7 => Self::Paused,
            _ => Self::Unknown,
        }
    }
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStartType {
    Boot,
    System,
    Automatic,
    Manual,
    Disabled,
    Unknown,
}

impl ServiceStartType {
    /// Map `QUERY_SERVICE_CONFIG.dwStartType` values.
    pub fn from_windows_code(code: u32) -> Self {
        match code {
            0 => Self::Boot,
            1 => Self::System,
            2 => Self::Automatic,
            3 => Self::Manual,
            4 => Self::Disabled,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    Win32Service,
    KernelDriver,
    FileSystemDriver,
    Unknown,
}

impl ServiceKind {
    /// Map `dwServiceType` bit flags (SERVICE_KERNEL_DRIVER=0x1,
    /// SERVICE_FILE_SYSTEM_DRIVER=0x2, SERVICE_WIN32=0x30).
    pub fn from_windows_code(code: u32) -> Self {
        if code & 0x1 != 0 {
            Self::KernelDriver
        } else if code & 0x2 != 0 {
            Self::FileSystemDriver
        } else if code & 0x30 != 0 {
            Self::Win32Service
        } else {
            Self::Unknown
        }
    }
}

/// One service or driver as reported by the SCM (§5.11).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ServiceRecord {
    pub name: String,
    pub display_name: String,
    pub kind: ServiceKind,
    pub state: ServiceState,
    pub start_type: ServiceStartType,
    pub pid: Option<u32>,
    pub binary_path: Option<String>,
    pub dependencies: Vec<String>,
}

impl ServiceRecord {
    fn to_event(
        &self,
        event_type: &str,
        config: &SystemCollectorConfig,
        at_ms: i64,
    ) -> EventEnvelope {
        EventEnvelope {
            schema_version: SCHEMA_VERSION,
            event_id: uuid::Uuid::new_v4().to_string(),
            event_type: event_type.to_string(),
            occurred_at: at_ms,
            observed_at: at_ms,
            ingested_at: now_ms(),
            source_id: config.source_id.clone(),
            provider: SYSTEM_PROVIDER.to_string(),
            host_id: config.host_id.clone(),
            entity_type: if matches!(self.kind, ServiceKind::Win32Service) {
                "service".to_string()
            } else {
                "driver".to_string()
            },
            entity_id: self.name.clone(),
            process_instance_id: None,
            correlation_id: None,
            causation_id: None,
            attribution: Attribution::Exact,
            confidence: config.observed_confidence,
            is_estimated: false,
            payload: serde_json::to_value(self).unwrap_or(serde_json::Value::Null),
            raw_evidence_reference: None,
        }
    }
}

/// A state/configuration transition between two snapshots.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceTransition {
    pub name: String,
    /// service.started | service.stopped | service.state_changed |
    /// service.appeared | service.removed | service.config_changed
    pub event_type: String,
    pub previous: Option<ServiceRecord>,
    pub current: Option<ServiceRecord>,
}

/// Pure diff between service snapshots — the tested core. Polling can miss
/// a start+stop pair inside one interval; that limitation is inherent and
/// documented, transitions are only what was actually observed.
pub fn diff_services(
    previous: &[ServiceRecord],
    current: &[ServiceRecord],
) -> Vec<ServiceTransition> {
    let prev: BTreeMap<&str, &ServiceRecord> =
        previous.iter().map(|s| (s.name.as_str(), s)).collect();
    let cur: BTreeMap<&str, &ServiceRecord> =
        current.iter().map(|s| (s.name.as_str(), s)).collect();
    let mut out = Vec::new();
    for (name, c) in &cur {
        match prev.get(name) {
            None => out.push(ServiceTransition {
                name: name.to_string(),
                event_type: "service.appeared".into(),
                previous: None,
                current: Some((*c).clone()),
            }),
            Some(p) => {
                if p.state != c.state {
                    let event_type = if c.state.is_running() && !p.state.is_running() {
                        "service.started"
                    } else if p.state.is_running() && c.state == ServiceState::Stopped {
                        "service.stopped"
                    } else {
                        "service.state_changed"
                    };
                    out.push(ServiceTransition {
                        name: name.to_string(),
                        event_type: event_type.into(),
                        previous: Some((*p).clone()),
                        current: Some((*c).clone()),
                    });
                } else if p.start_type != c.start_type
                    || p.binary_path != c.binary_path
                    || p.dependencies != c.dependencies
                {
                    out.push(ServiceTransition {
                        name: name.to_string(),
                        event_type: "service.config_changed".into(),
                        previous: Some((*p).clone()),
                        current: Some((*c).clone()),
                    });
                }
            }
        }
    }
    for (name, p) in &prev {
        if !cur.contains_key(name) {
            out.push(ServiceTransition {
                name: name.to_string(),
                event_type: "service.removed".into(),
                previous: Some((*p).clone()),
                current: None,
            });
        }
    }
    out
}

/// Point-in-time system facts (§5.12). Fields we cannot obtain on this
/// platform / in this workstream are `None`, with `limitations` saying why.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemSnapshot {
    pub observed_at_ms: i64,
    pub host_id: String,
    /// Milliseconds since boot (Windows `GetTickCount64`); `None` elsewhere.
    pub uptime_ms: Option<u64>,
    /// Derived boot instant (observed_at - uptime). Estimated: tick count
    /// excludes time spent asleep on some configurations.
    pub estimated_boot_at_ms: Option<i64>,
    pub service_count: Option<usize>,
    pub running_service_count: Option<usize>,
    pub driver_count: Option<usize>,
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollectorAvailability {
    Available,
    Unavailable,
}

/// Poll-based system collector.
pub struct SystemCollector {
    config: SystemCollectorConfig,
    previous: Option<Vec<ServiceRecord>>,
    availability: CollectorAvailability,
    pub status_detail: String,
}

impl SystemCollector {
    pub fn new(config: SystemCollectorConfig) -> Self {
        #[cfg(windows)]
        let (availability, status_detail) = (
            CollectorAvailability::Available,
            "SCM enumeration via EnumServicesStatusExW".to_string(),
        );
        #[cfg(not(windows))]
        let (availability, status_detail) = (
            CollectorAvailability::Unavailable,
            "service/driver inventory is Windows-only (SCM); unavailable on this platform"
                .to_string(),
        );
        Self {
            config,
            previous: None,
            availability,
            status_detail,
        }
    }

    pub fn availability(&self) -> CollectorAvailability {
        self.availability
    }

    /// Current service+driver inventory. Empty on non-Windows (see
    /// `availability()` — empty here means "cannot know", not "none exist").
    pub fn inventory(&self) -> Vec<ServiceRecord> {
        #[cfg(windows)]
        {
            match windows_scm::enumerate_services_and_drivers() {
                Ok(records) => records,
                Err(e) => {
                    tracing::warn!(error = %e, "SCM enumeration failed");
                    Vec::new()
                }
            }
        }
        #[cfg(not(windows))]
        {
            Vec::new()
        }
    }

    pub fn snapshot(&self) -> SystemSnapshot {
        let at = now_ms();
        let inventory = self.inventory();
        let (service_count, running, drivers) =
            if self.availability == CollectorAvailability::Available {
                (
                    Some(
                        inventory
                            .iter()
                            .filter(|s| s.kind == ServiceKind::Win32Service)
                            .count(),
                    ),
                    Some(inventory.iter().filter(|s| s.state.is_running()).count()),
                    Some(
                        inventory
                            .iter()
                            .filter(|s| s.kind != ServiceKind::Win32Service)
                            .count(),
                    ),
                )
            } else {
                (None, None, None)
            };
        let uptime_ms = platform_uptime_ms();
        SystemSnapshot {
            observed_at_ms: at,
            host_id: self.config.host_id.clone(),
            uptime_ms,
            estimated_boot_at_ms: uptime_ms.map(|u| at - u as i64),
            service_count,
            running_service_count: running,
            driver_count: drivers,
            limitations: vec![
                "devices, logon sessions, power/shutdown events not collected by this crate yet"
                    .to_string(),
                "service transitions are poll-observed; start+stop inside one poll interval can be missed"
                    .to_string(),
            ],
        }
    }

    /// Poll once: first call emits inventory (if configured), later calls
    /// emit only transitions.
    pub fn poll(&mut self) -> Vec<EventEnvelope> {
        let current = self.inventory();
        self.poll_with_snapshot(current)
    }

    /// Poll with an externally obtained snapshot. This is also the seam
    /// that makes the collector testable on non-Windows.
    pub fn poll_with_snapshot(&mut self, current: Vec<ServiceRecord>) -> Vec<EventEnvelope> {
        tracing::debug!(services = current.len(), "system poll");
        let at = now_ms();
        let events = match &self.previous {
            None => {
                if self.config.emit_initial_inventory {
                    current
                        .iter()
                        .map(|s| s.to_event("service.inventoried", &self.config, at))
                        .collect()
                } else {
                    Vec::new()
                }
            }
            Some(previous) => diff_services(previous, &current)
                .into_iter()
                .map(|t| {
                    let record = t.current.as_ref().or(t.previous.as_ref());
                    match record {
                        Some(r) => {
                            let mut ev = r.to_event(&t.event_type, &self.config, at);
                            if let Some(obj) = ev.payload.as_object_mut() {
                                obj.insert(
                                    "previous_state".into(),
                                    serde_json::to_value(t.previous.as_ref().map(|p| p.state))
                                        .unwrap_or(serde_json::Value::Null),
                                );
                            }
                            ev
                        }
                        None => unreachable!("transition always has a record"),
                    }
                })
                .collect(),
        };
        self.previous = Some(current);
        events
    }
}

fn platform_uptime_ms() -> Option<u64> {
    #[cfg(windows)]
    {
        Some(windows_scm::uptime_ms())
    }
    #[cfg(not(windows))]
    {
        // /proc/uptime is a real Linux source; reporting it is honest and
        // useful for development, while SCM data stays Unavailable.
        let text = std::fs::read_to_string("/proc/uptime").ok()?;
        let secs: f64 = text.split_whitespace().next()?.parse().ok()?;
        Some((secs * 1000.0) as u64)
    }
}

#[cfg(windows)]
mod windows_scm {
    //! Raw advapi32/kernel32 FFI for SCM enumeration. All `unsafe` confined
    //! here; handles closed on every path; two-call sizing pattern.
    use super::*;

    type Handle = *mut std::ffi::c_void;
    const SC_MANAGER_ENUMERATE_SERVICE: u32 = 0x0004;
    const SERVICE_QUERY_CONFIG: u32 = 0x0001;
    const SC_ENUM_PROCESS_INFO: u32 = 0;
    const SERVICE_WIN32: u32 = 0x30;
    const SERVICE_DRIVER: u32 = 0x0B;
    const SERVICE_STATE_ALL: u32 = 0x3;
    /// Sanity cap on enumeration buffer growth (64 MiB is far beyond any
    /// real service database).
    const MAX_ENUM_BUFFER_BYTES: u32 = 64 * 1024 * 1024;

    #[repr(C)]
    struct ServiceStatusProcess {
        service_type: u32,
        current_state: u32,
        controls_accepted: u32,
        win32_exit_code: u32,
        service_specific_exit_code: u32,
        check_point: u32,
        wait_hint: u32,
        process_id: u32,
        service_flags: u32,
    }

    #[repr(C)]
    struct EnumServiceStatusProcessW {
        service_name: *mut u16,
        display_name: *mut u16,
        status: ServiceStatusProcess,
    }

    #[repr(C)]
    struct QueryServiceConfigW {
        service_type: u32,
        start_type: u32,
        error_control: u32,
        binary_path_name: *mut u16,
        load_order_group: *mut u16,
        tag_id: u32,
        dependencies: *mut u16,
        service_start_name: *mut u16,
        display_name: *mut u16,
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenSCManagerW(
            machine_name: *const u16,
            database_name: *const u16,
            desired_access: u32,
        ) -> Handle;
        fn CloseServiceHandle(handle: Handle) -> i32;
        fn EnumServicesStatusExW(
            sc_manager: Handle,
            info_level: u32,
            service_type: u32,
            service_state: u32,
            services: *mut u8,
            buf_size: u32,
            bytes_needed: *mut u32,
            services_returned: *mut u32,
            resume_handle: *mut u32,
            group_name: *const u16,
        ) -> i32;
        fn OpenServiceW(
            sc_manager: Handle,
            service_name: *const u16,
            desired_access: u32,
        ) -> Handle;
        fn QueryServiceConfigW(
            service: Handle,
            config: *mut u8,
            buf_size: u32,
            bytes_needed: *mut u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount64() -> u64;
        fn GetLastError() -> u32;
    }

    pub fn uptime_ms() -> u64 {
        unsafe { GetTickCount64() }
    }

    unsafe fn read_wide(ptr: *const u16) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        Some(String::from_utf16_lossy(slice))
    }

    unsafe fn read_wide_multi(ptr: *const u16) -> Vec<String> {
        let mut out = Vec::new();
        if ptr.is_null() {
            return out;
        }
        let mut offset = 0usize;
        loop {
            if *ptr.add(offset) == 0 {
                break;
            }
            let mut len = 0usize;
            while *ptr.add(offset + len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr.add(offset), len);
            out.push(String::from_utf16_lossy(slice));
            offset += len + 1;
        }
        out
    }

    fn query_config(
        scm: Handle,
        name_wide: &[u16],
    ) -> (ServiceStartType, Option<String>, Vec<String>) {
        unsafe {
            let service = OpenServiceW(scm, name_wide.as_ptr(), SERVICE_QUERY_CONFIG);
            if service.is_null() {
                return (ServiceStartType::Unknown, None, Vec::new());
            }
            let mut needed = 0u32;
            QueryServiceConfigW(service, std::ptr::null_mut(), 0, &mut needed);
            let mut result = (ServiceStartType::Unknown, None, Vec::new());
            if needed > 0 && needed <= MAX_ENUM_BUFFER_BYTES {
                let mut buf = vec![0u8; needed as usize];
                if QueryServiceConfigW(service, buf.as_mut_ptr(), needed, &mut needed) != 0 {
                    let cfg = &*(buf.as_ptr() as *const QueryServiceConfigW);
                    result = (
                        ServiceStartType::from_windows_code(cfg.start_type),
                        read_wide(cfg.binary_path_name),
                        read_wide_multi(cfg.dependencies),
                    );
                }
            }
            CloseServiceHandle(service);
            result
        }
    }

    fn enumerate_kind(scm: Handle, service_type: u32) -> Result<Vec<ServiceRecord>, String> {
        unsafe {
            let mut needed = 0u32;
            let mut returned = 0u32;
            EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                service_type,
                SERVICE_STATE_ALL,
                std::ptr::null_mut(),
                0,
                &mut needed,
                &mut returned,
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if needed == 0 || needed > MAX_ENUM_BUFFER_BYTES {
                return Err(format!(
                    "EnumServicesStatusExW sizing failed, needed={needed}"
                ));
            }
            let mut buf = vec![0u8; needed as usize];
            let ok = EnumServicesStatusExW(
                scm,
                SC_ENUM_PROCESS_INFO,
                service_type,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr(),
                needed,
                &mut needed,
                &mut returned,
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if ok == 0 {
                return Err(format!(
                    "EnumServicesStatusExW failed, error={}",
                    GetLastError()
                ));
            }
            let entries = std::slice::from_raw_parts(
                buf.as_ptr() as *const EnumServiceStatusProcessW,
                returned as usize,
            );
            let mut out = Vec::with_capacity(entries.len());
            for entry in entries {
                let name = read_wide(entry.service_name).unwrap_or_default();
                if name.is_empty() {
                    continue;
                }
                let name_wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                let (start_type, binary_path, dependencies) = query_config(scm, &name_wide);
                out.push(ServiceRecord {
                    name,
                    display_name: read_wide(entry.display_name).unwrap_or_default(),
                    kind: ServiceKind::from_windows_code(entry.status.service_type),
                    state: ServiceState::from_windows_code(entry.status.current_state),
                    start_type,
                    pid: if entry.status.process_id == 0 {
                        None
                    } else {
                        Some(entry.status.process_id)
                    },
                    binary_path,
                    dependencies,
                });
            }
            Ok(out)
        }
    }

    pub fn enumerate_services_and_drivers() -> Result<Vec<ServiceRecord>, String> {
        unsafe {
            let scm = OpenSCManagerW(
                std::ptr::null(),
                std::ptr::null(),
                SC_MANAGER_ENUMERATE_SERVICE,
            );
            if scm.is_null() {
                return Err(format!("OpenSCManagerW failed, error={}", GetLastError()));
            }
            let mut all = enumerate_kind(scm, SERVICE_WIN32).unwrap_or_default();
            // Drivers are best-effort: some environments restrict them.
            match enumerate_kind(scm, SERVICE_DRIVER) {
                Ok(drivers) => all.extend(drivers),
                Err(e) => tracing::warn!(error = %e, "driver enumeration failed"),
            }
            CloseServiceHandle(scm);
            Ok(all)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svc(name: &str, state: ServiceState) -> ServiceRecord {
        ServiceRecord {
            name: name.into(),
            display_name: name.into(),
            kind: ServiceKind::Win32Service,
            state,
            start_type: ServiceStartType::Automatic,
            pid: None,
            binary_path: Some("C:\\svc.exe".into()),
            dependencies: vec![],
        }
    }

    #[test]
    fn windows_code_mappings() {
        assert_eq!(ServiceState::from_windows_code(4), ServiceState::Running);
        assert_eq!(ServiceState::from_windows_code(99), ServiceState::Unknown);
        assert_eq!(
            ServiceStartType::from_windows_code(2),
            ServiceStartType::Automatic
        );
        assert_eq!(
            ServiceKind::from_windows_code(0x1),
            ServiceKind::KernelDriver
        );
        assert_eq!(
            ServiceKind::from_windows_code(0x10),
            ServiceKind::Win32Service
        );
    }

    #[test]
    fn diff_detects_start_stop_appear_remove_config() {
        let prev = vec![
            svc("A", ServiceState::Stopped),
            svc("B", ServiceState::Running),
            svc("C", ServiceState::Running),
            svc("D", ServiceState::Running),
        ];
        let mut d = svc("D", ServiceState::Running);
        d.start_type = ServiceStartType::Disabled;
        let cur = vec![
            svc("A", ServiceState::Running),
            svc("B", ServiceState::Stopped),
            d,
            svc("E", ServiceState::Running),
        ];
        let diff = diff_services(&prev, &cur);
        let types: Vec<(&str, &str)> = diff
            .iter()
            .map(|t| (t.name.as_str(), t.event_type.as_str()))
            .collect();
        assert!(types.contains(&("A", "service.started")));
        assert!(types.contains(&("B", "service.stopped")));
        assert!(types.contains(&("C", "service.removed")));
        assert!(types.contains(&("D", "service.config_changed")));
        assert!(types.contains(&("E", "service.appeared")));
        assert!(diff_services(&cur, &cur).is_empty());
    }

    #[test]
    fn collector_first_poll_inventory_then_transitions() {
        let mut c = SystemCollector::new(SystemCollectorConfig::default());
        let first = c.poll_with_snapshot(vec![svc("A", ServiceState::Stopped)]);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].event_type, "service.inventoried");
        let second = c.poll_with_snapshot(vec![svc("A", ServiceState::Running)]);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].event_type, "service.started");
        assert_eq!(second[0].attribution, Attribution::Exact);
        assert!(c
            .poll_with_snapshot(vec![svc("A", ServiceState::Running)])
            .is_empty());
    }

    #[test]
    fn snapshot_is_honest_on_this_platform() {
        let c = SystemCollector::new(SystemCollectorConfig::default());
        let snap = c.snapshot();
        assert!(!snap.limitations.is_empty());
        #[cfg(not(windows))]
        {
            assert_eq!(c.availability(), CollectorAvailability::Unavailable);
            assert_eq!(snap.service_count, None);
        }
    }
}
