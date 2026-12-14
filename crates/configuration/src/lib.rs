//! Centralized configuration (Technical Requirements §6): every default and
//! limit is a named constant here with its justification; no other crate
//! hardcodes environment-dependent values. Precedence: defaults < TOML file
//! < `EI_*` environment overrides.
//!
//! Safe-by-default (plan §2.7, §18): cloud AI, control actions, WFP
//! observation, packet capture and Sysmon are all OFF until explicitly
//! enabled by the user.

use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

// ---------------------------------------------------------------------------
// Defaults. Each value is justified; changing one is a deliberate decision.
// ---------------------------------------------------------------------------

/// Per-machine data directory on Windows 11 (plan §13.3: the service runs
/// independently of any user session, so ProgramData, not AppData).
pub const DEFAULT_DATA_DIR: &str = r"C:\ProgramData\EndpointIntelligence";
/// SQLite source-of-truth file inside the data directory (plan §9.1).
pub const DEFAULT_DATABASE_FILE_NAME: &str = "endpoint-intelligence.db";
/// Named-pipe endpoint for desktop<->service IPC (plan §13.1, §13.4).
pub const DEFAULT_PIPE_NAME: &str = r"\\.\pipe\endpoint-intelligence";
/// Least-privilege service identity; LocalSystem is never assumed (§13.3).
pub const DEFAULT_SERVICE_ACCOUNT: &str = r"NT AUTHORITY\LocalService";
/// Default collection profile: daily-use monitoring (plan §16).
pub const DEFAULT_PROFILE: &str = "standard";
/// 30 days balances historical investigation against disk growth (§9.4);
/// user-adjustable, destructive shortening needs approval (§25).
pub const DEFAULT_RETENTION_DAYS: u32 = 30;
/// Upper retention bound (10 years) to catch unit mistakes in config files.
pub const MAX_RETENTION_DAYS: u32 = 3_650;
/// 4 MiB IPC *frame* cap. Larger logical responses are split into chunk
/// frames by ei-ipc-server (alpha.3 incorrectly treated this as a whole-
/// response cap, so a real machine's ~5.8 MiB topology response could not
/// be delivered). The frame bound still prevents a hostile/buggy peer from
/// forcing unbounded allocation for one frame (§13.4).
pub const DEFAULT_IPC_MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
/// Smallest accepted IPC frame cap; below this even a handshake is at risk.
pub const MIN_IPC_MAX_MESSAGE_BYTES: usize = 1_024;
/// Largest accepted IPC frame cap. Chunking makes larger frames unnecessary;
/// this bound catches unit mistakes and limits per-frame allocation.
pub const MAX_IPC_MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
/// 64 MiB assembled-response cap: comfortably above real-machine topology
/// and bounded query payloads, while chunk assembly remains finite.
pub const DEFAULT_IPC_MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
/// Absolute assembled-response bound (256 MiB) to catch unit mistakes.
pub const MAX_IPC_MAX_RESPONSE_BYTES: usize = 256 * 1024 * 1024;
/// IPC requests per second per client: far above UI query rates, low enough
/// to bound abuse (§13.4 rate limiting).
pub const DEFAULT_IPC_RATE_LIMIT_PER_SEC: u32 = 100;
/// First desktop reconnect delay after an IPC failure. Short enough for a
/// service restart to recover inside one UI poll, long enough to avoid a
/// tight reconnect loop against a broken pipe.
pub const DEFAULT_IPC_RECONNECT_INITIAL_DELAY_MS: u64 = 250;
/// Reconnect backoff ceiling: a down service is retried at most this often,
/// so the UI remains responsive without spinning on pipe opens.
pub const DEFAULT_IPC_RECONNECT_MAX_DELAY_MS: u64 = 5_000;
/// Absolute reconnect-delay bound (one minute) to catch unit mistakes.
pub const MAX_IPC_RECONNECT_DELAY_MS: u64 = 60_000;
/// 1 s process polling keeps UI latency under the §17 one-second target
/// while snapshot cost stays negligible versus ETW event streams.
pub const DEFAULT_PROCESS_POLL_INTERVAL_MS: u64 = 1_000;
/// 1 s network polling: IP Helper is snapshot-based (§6.2), so this bounds
/// how stale connection attribution can be.
pub const DEFAULT_NETWORK_POLL_INTERVAL_MS: u64 = 1_000;
/// Poll intervals below 100 ms would burn CPU for no visible UI gain (§17).
pub const MIN_POLL_INTERVAL_MS: u64 = 100;
/// Local AI endpoint default: Ollama's loopback API (plan §11.2). Loopback
/// only — raw telemetry never leaves the machine by default (§2.5).
pub const DEFAULT_AI_LOCAL_ENDPOINT: &str = "http://127.0.0.1:11434";
/// No cloud endpoint by default; cloud AI requires explicit consent (§11.3).
pub const DEFAULT_AI_CLOUD_ENDPOINT: &str = "";
pub const DEFAULT_LOG_LEVEL: &str = "info";
/// Accepted log levels (tracing-subscriber EnvFilter vocabulary).
pub const LOG_LEVELS: [&str; 5] = ["trace", "debug", "info", "warn", "error"];
/// Environment override prefix.
pub const ENV_PREFIX: &str = "EI_";

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse config TOML: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid configuration: {0}")]
    Invalid(String),
    #[error("invalid environment override {name}={value:?}: {reason}")]
    Env {
        name: String,
        value: String,
        reason: String,
    },
}

pub type Result<T> = std::result::Result<T, ConfigError>;

/// Data collection profiles (plan §16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CollectionProfile {
    /// Daily use: lifecycle, CPU/memory, basic disk, network metadata,
    /// important system events, basic file events.
    #[default]
    Standard,
    /// Detailed exploration: extended file/socket/flow telemetry.
    Deep,
    /// Targeted investigation: high-detail capture, evidence preservation.
    Forensic,
}

impl CollectionProfile {
    pub fn as_str(&self) -> &'static str {
        match self {
            CollectionProfile::Standard => "standard",
            CollectionProfile::Deep => "deep",
            CollectionProfile::Forensic => "forensic",
        }
    }
    pub fn parse(s: &str) -> Option<CollectionProfile> {
        match s.trim().to_ascii_lowercase().as_str() {
            "standard" => Some(CollectionProfile::Standard),
            "deep" => Some(CollectionProfile::Deep),
            "forensic" => Some(CollectionProfile::Forensic),
            _ => None,
        }
    }
    pub fn settings(&self) -> ProfileSettings {
        ProfileSettings::for_profile(*self)
    }
}

/// Which collectors/detail a profile enables (plan §16, §9.5 storage tiers).
/// Packet capture is only *permitted* by the forensic profile; the separate
/// `packet_capture_enabled` config flag must also be on (§18).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProfileSettings {
    pub profile: CollectionProfile,
    pub process_lifecycle: bool,
    pub resource_metrics: bool,
    pub basic_disk_io: bool,
    pub network_metadata: bool,
    pub system_events: bool,
    pub basic_file_events: bool,
    pub detailed_file_events: bool,
    pub socket_events: bool,
    pub flow_statistics: bool,
    pub extended_network_telemetry: bool,
    pub extended_resource_history: bool,
    pub registry_events: bool,
    pub packet_capture_permitted: bool,
    pub evidence_preservation: bool,
    /// Human-facing detail label: "standard" | "deep" | "forensic".
    pub detail_level: String,
}

impl ProfileSettings {
    pub fn for_profile(profile: CollectionProfile) -> Self {
        let deep = matches!(
            profile,
            CollectionProfile::Deep | CollectionProfile::Forensic
        );
        let forensic = matches!(profile, CollectionProfile::Forensic);
        Self {
            profile,
            process_lifecycle: true,
            resource_metrics: true,
            basic_disk_io: true,
            network_metadata: true,
            system_events: true,
            basic_file_events: true,
            detailed_file_events: deep,
            socket_events: deep,
            flow_statistics: deep,
            extended_network_telemetry: deep,
            extended_resource_history: deep,
            registry_events: deep,
            packet_capture_permitted: forensic,
            evidence_preservation: forensic,
            detail_level: profile.as_str().to_string(),
        }
    }
}

/// Application configuration. All fields have defaults, so a TOML file may
/// specify only what it overrides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub data_dir: String,
    pub database_path: String,
    pub pipe_name: String,
    pub service_account: String,
    pub profile: String,
    pub retention_days: u32,
    pub ipc_max_message_bytes: usize,
    pub ipc_max_response_bytes: usize,
    pub ipc_rate_limit_per_sec: u32,
    pub ipc_reconnect_initial_delay_ms: u64,
    pub ipc_reconnect_max_delay_ms: u64,
    pub process_poll_interval_ms: u64,
    pub network_poll_interval_ms: u64,
    pub file_watch_paths: Vec<String>,
    pub ai_local_endpoint: String,
    pub ai_cloud_endpoint: String,
    pub ai_cloud_enabled: bool,
    pub control_enabled: bool,
    pub wfp_observation_enabled: bool,
    pub packet_capture_enabled: bool,
    pub sysmon_enabled: bool,
    pub log_level: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            data_dir: DEFAULT_DATA_DIR.to_string(),
            database_path: format!("{DEFAULT_DATA_DIR}\\{DEFAULT_DATABASE_FILE_NAME}"),
            pipe_name: DEFAULT_PIPE_NAME.to_string(),
            service_account: DEFAULT_SERVICE_ACCOUNT.to_string(),
            profile: DEFAULT_PROFILE.to_string(),
            retention_days: DEFAULT_RETENTION_DAYS,
            ipc_max_message_bytes: DEFAULT_IPC_MAX_MESSAGE_BYTES,
            ipc_max_response_bytes: DEFAULT_IPC_MAX_RESPONSE_BYTES,
            ipc_rate_limit_per_sec: DEFAULT_IPC_RATE_LIMIT_PER_SEC,
            ipc_reconnect_initial_delay_ms: DEFAULT_IPC_RECONNECT_INITIAL_DELAY_MS,
            ipc_reconnect_max_delay_ms: DEFAULT_IPC_RECONNECT_MAX_DELAY_MS,
            process_poll_interval_ms: DEFAULT_PROCESS_POLL_INTERVAL_MS,
            network_poll_interval_ms: DEFAULT_NETWORK_POLL_INTERVAL_MS,
            file_watch_paths: Vec::new(),
            ai_local_endpoint: DEFAULT_AI_LOCAL_ENDPOINT.to_string(),
            ai_cloud_endpoint: DEFAULT_AI_CLOUD_ENDPOINT.to_string(),
            ai_cloud_enabled: false,
            control_enabled: false,
            wfp_observation_enabled: false,
            packet_capture_enabled: false,
            sysmon_enabled: false,
            log_level: DEFAULT_LOG_LEVEL.to_string(),
        }
    }
}

impl AppConfig {
    /// Loads defaults, overlays the TOML file at `path` when given (a missing
    /// file is an error only when a path was explicitly supplied), then
    /// applies `EI_*` environment overrides, then validates.
    pub fn load(path: Option<&Path>) -> Result<AppConfig> {
        let mut config = match path {
            Some(p) => {
                let text = std::fs::read_to_string(p).map_err(|source| ConfigError::Read {
                    path: p.display().to_string(),
                    source,
                })?;
                Self::from_toml_str(&text)?
            }
            None => AppConfig::default(),
        };
        config.apply_env(std::env::vars())?;
        config.validate()?;
        Ok(config)
    }

    pub fn from_toml_str(text: &str) -> Result<AppConfig> {
        let config: AppConfig = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    pub fn to_toml_string(&self) -> std::result::Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Applies `EI_<FIELD>` overrides from an iterator of (name, value)
    /// pairs, so tests do not mutate process environment.
    pub fn apply_env<I>(&mut self, vars: I) -> Result<()>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        for (name, value) in vars {
            let Some(field) = name.strip_prefix(ENV_PREFIX) else {
                continue;
            };
            let err = |reason: &str| ConfigError::Env {
                name: name.clone(),
                value: value.clone(),
                reason: reason.to_string(),
            };
            match field {
                "DATA_DIR" => self.data_dir = value,
                "DATABASE_PATH" => self.database_path = value,
                "PIPE_NAME" => self.pipe_name = value,
                "SERVICE_ACCOUNT" => self.service_account = value,
                "PROFILE" => self.profile = value,
                "RETENTION_DAYS" => {
                    self.retention_days = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                "IPC_MAX_MESSAGE_BYTES" => {
                    self.ipc_max_message_bytes = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                "IPC_MAX_RESPONSE_BYTES" => {
                    self.ipc_max_response_bytes = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                "IPC_RATE_LIMIT_PER_SEC" => {
                    self.ipc_rate_limit_per_sec = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                "IPC_RECONNECT_INITIAL_DELAY_MS" => {
                    self.ipc_reconnect_initial_delay_ms = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                "IPC_RECONNECT_MAX_DELAY_MS" => {
                    self.ipc_reconnect_max_delay_ms = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                "PROCESS_POLL_INTERVAL_MS" => {
                    self.process_poll_interval_ms = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                "NETWORK_POLL_INTERVAL_MS" => {
                    self.network_poll_interval_ms = value
                        .parse()
                        .map_err(|_| err("expected unsigned integer"))?
                }
                // Comma-separated list; empty value clears the list.
                "FILE_WATCH_PATHS" => {
                    self.file_watch_paths = value
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                }
                "AI_LOCAL_ENDPOINT" => self.ai_local_endpoint = value,
                "AI_CLOUD_ENDPOINT" => self.ai_cloud_endpoint = value,
                "AI_CLOUD_ENABLED" => {
                    self.ai_cloud_enabled =
                        parse_bool(&value).ok_or_else(|| err("expected true/false"))?
                }
                "CONTROL_ENABLED" => {
                    self.control_enabled =
                        parse_bool(&value).ok_or_else(|| err("expected true/false"))?
                }
                "WFP_OBSERVATION_ENABLED" => {
                    self.wfp_observation_enabled =
                        parse_bool(&value).ok_or_else(|| err("expected true/false"))?
                }
                "PACKET_CAPTURE_ENABLED" => {
                    self.packet_capture_enabled =
                        parse_bool(&value).ok_or_else(|| err("expected true/false"))?
                }
                "SYSMON_ENABLED" => {
                    self.sysmon_enabled =
                        parse_bool(&value).ok_or_else(|| err("expected true/false"))?
                }
                "LOG_LEVEL" => self.log_level = value,
                _ => {} // Unknown EI_* variables are ignored, not fatal.
            }
        }
        Ok(())
    }

    pub fn collection_profile(&self) -> CollectionProfile {
        CollectionProfile::parse(&self.profile).unwrap_or_default()
    }

    pub fn profile_settings(&self) -> ProfileSettings {
        self.collection_profile().settings()
    }

    pub fn validate(&self) -> Result<()> {
        let invalid = |msg: &str| ConfigError::Invalid(msg.to_string());
        if self.data_dir.trim().is_empty() {
            return Err(invalid("data_dir must not be empty"));
        }
        if self.database_path.trim().is_empty() {
            return Err(invalid("database_path must not be empty"));
        }
        if self.pipe_name.trim().is_empty() || self.pipe_name.chars().any(char::is_whitespace) {
            return Err(invalid(
                "pipe_name must be non-empty and contain no whitespace",
            ));
        }
        if self.service_account.trim().is_empty() {
            return Err(invalid("service_account must not be empty"));
        }
        if CollectionProfile::parse(&self.profile).is_none() {
            return Err(invalid("profile must be one of: standard, deep, forensic"));
        }
        if self.retention_days == 0 || self.retention_days > MAX_RETENTION_DAYS {
            return Err(invalid("retention_days must be between 1 and 3650"));
        }
        if self.ipc_max_message_bytes < MIN_IPC_MAX_MESSAGE_BYTES
            || self.ipc_max_message_bytes > MAX_IPC_MAX_MESSAGE_BYTES
        {
            return Err(invalid(
                "ipc_max_message_bytes must be between 1024 and 16777216 bytes",
            ));
        }
        if self.ipc_max_response_bytes < self.ipc_max_message_bytes
            || self.ipc_max_response_bytes > MAX_IPC_MAX_RESPONSE_BYTES
        {
            return Err(invalid(
                "ipc_max_response_bytes must be at least ipc_max_message_bytes and at most 268435456 bytes",
            ));
        }
        if self.ipc_rate_limit_per_sec == 0 {
            return Err(invalid("ipc_rate_limit_per_sec must be at least 1"));
        }
        if self.ipc_reconnect_initial_delay_ms == 0
            || self.ipc_reconnect_max_delay_ms < self.ipc_reconnect_initial_delay_ms
            || self.ipc_reconnect_max_delay_ms > MAX_IPC_RECONNECT_DELAY_MS
        {
            return Err(invalid(
                "ipc reconnect delays must satisfy 0 < initial <= max <= 60000 ms",
            ));
        }
        if self.process_poll_interval_ms < MIN_POLL_INTERVAL_MS
            || self.network_poll_interval_ms < MIN_POLL_INTERVAL_MS
        {
            return Err(invalid("poll intervals must be at least 100 ms"));
        }
        if !LOG_LEVELS.contains(&self.log_level.to_ascii_lowercase().as_str()) {
            return Err(invalid(
                "log_level must be one of: trace, debug, info, warn, error",
            ));
        }
        for (field, endpoint) in [
            ("ai_local_endpoint", &self.ai_local_endpoint),
            ("ai_cloud_endpoint", &self.ai_cloud_endpoint),
        ] {
            if !endpoint.is_empty()
                && !endpoint.starts_with("http://")
                && !endpoint.starts_with("https://")
            {
                return Err(ConfigError::Invalid(format!(
                    "{field} must be empty or an http(s) URL"
                )));
            }
        }
        if self.ai_cloud_enabled && self.ai_cloud_endpoint.trim().is_empty() {
            return Err(invalid(
                "ai_cloud_enabled requires ai_cloud_endpoint to be set (explicit consent, plan §11.3)",
            ));
        }
        if self.packet_capture_enabled && !self.profile_settings().packet_capture_permitted {
            return Err(invalid(
                "packet_capture_enabled requires the forensic profile (plan §16)",
            ));
        }
        Ok(())
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe_and_valid() {
        let c = AppConfig::default();
        c.validate().unwrap();
        assert!(!c.ai_cloud_enabled && !c.control_enabled && !c.wfp_observation_enabled);
        assert!(!c.packet_capture_enabled && !c.sysmon_enabled);
        assert_eq!(c.service_account, DEFAULT_SERVICE_ACCOUNT);
        assert_eq!(c.collection_profile(), CollectionProfile::Standard);
    }

    #[test]
    fn partial_toml_overlays_defaults() {
        let c = AppConfig::from_toml_str("profile = \"deep\"\nretention_days = 7\n").unwrap();
        assert_eq!(c.collection_profile(), CollectionProfile::Deep);
        assert_eq!(c.retention_days, 7);
        assert_eq!(c.pipe_name, DEFAULT_PIPE_NAME);
    }

    #[test]
    fn env_overrides_win_and_parse_types() {
        let mut c = AppConfig::default();
        c.apply_env([
            ("EI_PROFILE".into(), "forensic".into()),
            ("EI_RETENTION_DAYS".into(), "90".into()),
            ("EI_CONTROL_ENABLED".into(), "true".into()),
            ("EI_IPC_MAX_RESPONSE_BYTES".into(), "8388608".into()),
            ("EI_FILE_WATCH_PATHS".into(), r"C:\Users, D:\Data".into()),
            ("UNRELATED".into(), "x".into()),
        ])
        .unwrap();
        c.validate().unwrap();
        assert_eq!(c.collection_profile(), CollectionProfile::Forensic);
        assert_eq!(c.retention_days, 90);
        assert!(c.control_enabled);
        assert_eq!(c.ipc_max_response_bytes, 8 * 1024 * 1024);
        assert_eq!(c.file_watch_paths.len(), 2);
    }

    #[test]
    fn invalid_values_are_rejected() {
        assert!(AppConfig::from_toml_str("profile = \"turbo\"\n").is_err());
        assert!(AppConfig::from_toml_str("retention_days = 0\n").is_err());
        assert!(AppConfig::from_toml_str("ai_cloud_enabled = true\n").is_err());
        // Packet capture outside forensic profile is refused.
        assert!(AppConfig::from_toml_str("packet_capture_enabled = true\n").is_err());
        // Assembled-response cap cannot be below one frame or unbounded.
        assert!(AppConfig::from_toml_str("ipc_max_response_bytes = 1024\n").is_err());
        assert!(AppConfig::from_toml_str("ipc_max_message_bytes = 33554432\n").is_err());
        let mut c = AppConfig::default();
        assert!(c
            .apply_env([("EI_RETENTION_DAYS".into(), "soon".into())])
            .is_err());
    }

    #[test]
    fn profile_settings_scale_with_detail() {
        let standard = CollectionProfile::Standard.settings();
        assert!(standard.process_lifecycle && !standard.detailed_file_events);
        assert!(!standard.packet_capture_permitted);
        let forensic = CollectionProfile::Forensic.settings();
        assert!(forensic.detailed_file_events && forensic.packet_capture_permitted);
        assert!(forensic.evidence_preservation);
    }

    #[test]
    fn load_without_path_uses_defaults() {
        // EI_* vars are not set in the test environment.
        let c = AppConfig::load(None).unwrap();
        assert_eq!(c.profile, DEFAULT_PROFILE);
    }
}
