//! Agent runtime (plan §13, §16): wires configuration, storage, ingestion
//! and every collector into one poll loop, and answers IPC queries/control
//! requests. The Windows Service host owns transport + authentication; this
//! crate owns behaviour, so it is testable on any platform with an
//! in-memory store. Collectors that cannot run here report honest
//! `Unavailable`/`Disabled` health — the runtime never fabricates data.

pub mod update;

use ei_common::{
    CollectorHealth, EventEnvelope, GraphEntityKind, GraphNeighborhoodRequest,
    GraphRelationshipKind,
};
use ei_configuration::AppConfig;
use ei_control_engine::{ControlEngine, Policy, PolicyAction};
use ei_event_ingestion::{EntityResolver, IngestionPipeline};
use ei_file_intelligence::{FileCollector, FileCollectorConfig, RegistryCollector};
use ei_ipc_server::{
    authorize, operations, query_kinds, ControlRequest, ControlResponse, HealthResponse,
    QueryRequest, QueryResponse, Role,
};
use ei_process_intelligence::ProcessCollector;
use ei_storage_sqlite::{EventFilter, EventStore};
use ei_system_intelligence::{SystemCollector, SystemCollectorConfig};
use ei_telemetry::Collector;
use ei_telemetry_etw::EtwCollector;
use ei_telemetry_iphelper::IpHelperCollector;
use ei_telemetry_packet::PacketCollector;
use ei_telemetry_sysmon::SysmonCollector;
use ei_telemetry_wfp::WfpCollector;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Ingestion buffer capacity: at the §17 ceiling of 5,000 events/sec this
/// absorbs ~2 s of storage stall; loss beyond it is counted, not hidden.
pub const INGESTION_CAPACITY: usize = 10_000;
/// Default page size when a query does not specify a limit.
pub const DEFAULT_QUERY_LIMIT: usize = 500;
/// Hard cap on query page size (bounds IPC frame size).
pub const MAX_QUERY_LIMIT: usize = 5_000;
/// Registry keys watched in deep/forensic profiles. Deliberately the
/// classic persistence locations (plan §5.7); values are treated as
/// sensitive and redacted before any AI export by the AI orchestrator.
pub const REGISTRY_WATCH_KEYS: &[&str] = &[
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    r"HKLM\SYSTEM\CurrentControlSet\Services",
];

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    #[error("storage error: {0}")]
    Storage(String),
    #[error("configuration error: {0}")]
    Config(String),
}

pub type RuntimeResult<T> = Result<T, RuntimeError>;

pub struct AgentRuntime {
    config: AppConfig,
    host_id: String,
    store: EventStore,
    ingestion: IngestionPipeline,
    resolver: EntityResolver,
    process: ProcessCollector,
    etw: EtwCollector,
    network: IpHelperCollector,
    wfp: WfpCollector,
    packet: PacketCollector,
    sysmon: SysmonCollector,
    file: Option<FileCollector>,
    file_status: String,
    registry: Option<RegistryCollector>,
    system: SystemCollector,
    control: ControlEngine,
    started_at: i64,
    last_process_poll: i64,
    last_network_poll: i64,
    last_prune: i64,
}

impl AgentRuntime {
    /// Open the configured database and wire all collectors. Profile
    /// gating (plan §16) is applied here: registry watching only in
    /// deep/forensic, packet capture only when config enables it (which
    /// config validation already restricts to forensic), WFP/Sysmon only
    /// when their config flags are on.
    pub fn new(config: AppConfig) -> RuntimeResult<Self> {
        let store = EventStore::open(&config.database_path)
            .map_err(|e| RuntimeError::Storage(e.to_string()))?;
        Self::with_store(config, store)
    }

    pub fn with_store(config: AppConfig, store: EventStore) -> RuntimeResult<Self> {
        config
            .validate()
            .map_err(|e| RuntimeError::Config(e.to_string()))?;
        let host_id = ei_telemetry::host_id();
        let profile = config.collection_profile();
        let settings = config.profile_settings();

        let (file, file_status) = if config.file_watch_paths.is_empty() {
            (
                None,
                "no file_watch_paths configured; file collector idle".to_string(),
            )
        } else {
            let paths: Vec<PathBuf> = config.file_watch_paths.iter().map(PathBuf::from).collect();
            let file_config = FileCollectorConfig {
                host_id: host_id.clone(),
                ..Default::default()
            };
            match FileCollector::with_config(paths, profile, file_config) {
                Ok(collector) => {
                    let status = if collector.unwatched_paths.is_empty() {
                        "watching configured paths".to_string()
                    } else {
                        format!("unwatched: {}", collector.unwatched_paths.join("; "))
                    };
                    (Some(collector), status)
                }
                Err(e) => (None, format!("file collector failed to start: {e}")),
            }
        };

        let registry = if settings.registry_events {
            let file_config = FileCollectorConfig {
                host_id: host_id.clone(),
                ..Default::default()
            };
            Some(RegistryCollector::new(
                REGISTRY_WATCH_KEYS.iter().map(|s| s.to_string()).collect(),
                file_config,
            ))
        } else {
            None
        };

        let packet_path =
            PathBuf::from(&config.data_dir).join(ei_telemetry_packet::DEFAULT_CAPTURE_FILE);
        let system_config = SystemCollectorConfig {
            host_id: host_id.clone(),
            ..Default::default()
        };

        Ok(Self {
            process: ProcessCollector::new(host_id.clone()),
            etw: EtwCollector::new(host_id.clone(), ei_telemetry_etw::DEFAULT_SESSION_NAME),
            network: IpHelperCollector::new(host_id.clone()),
            wfp: WfpCollector::new(host_id.clone(), config.wfp_observation_enabled),
            packet: PacketCollector::new(
                host_id.clone(),
                config.packet_capture_enabled,
                packet_path,
            ),
            sysmon: SysmonCollector::new(host_id.clone(), config.sysmon_enabled),
            file,
            file_status,
            registry,
            system: SystemCollector::new(system_config),
            control: ControlEngine::new(config.control_enabled),
            started_at: ei_telemetry::now_ms(),
            last_process_poll: 0,
            last_network_poll: 0,
            last_prune: 0,
            ingestion: IngestionPipeline::new(INGESTION_CAPACITY),
            resolver: EntityResolver::new(),
            host_id,
            store,
            config,
        })
    }

    pub fn config(&self) -> &AppConfig {
        &self.config
    }
    pub fn store(&self) -> &EventStore {
        &self.store
    }
    pub fn host_id(&self) -> &str {
        &self.host_id
    }

    fn submit_events(&mut self, events: Vec<EventEnvelope>) {
        for event in events {
            match self.ingestion.submit(event) {
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "event rejected by ingestion"),
            }
        }
    }

    fn poll_collector<C: Collector>(&mut self, collector: &mut C) {
        match collector.poll() {
            Ok(events) => self.submit_events(events),
            Err(e) => tracing::debug!(collector = collector.id(), error = %e, "collector poll"),
        }
        let health = collector.health();
        if let Err(e) = self.store.record_health(&health) {
            tracing::warn!(error = %e, "recording collector health failed");
        }
    }

    /// Resolve provisional process identities to durable instance ids and
    /// persist the latest instances (PID-reuse safe via the resolver).
    fn persist_processes(&mut self) {
        let instances: Vec<_> = self.process.latest_instances().to_vec();
        for mut instance in instances {
            let resolved = self.resolver.resolve_process(
                instance.pid,
                instance.started_at,
                instance.parent_pid,
            );
            instance.parent_instance_id = self.resolver.parent_of(&resolved).map(|s| s.to_string());
            instance.instance_id = resolved;
            if let Err(e) = self.store.upsert_process_instance(&instance) {
                tracing::warn!(error = %e, "upsert process instance failed");
            }
        }
    }

    fn persist_connections(&mut self) {
        let connections: Vec<_> = self.network.latest_connections().to_vec();
        for mut connection in connections {
            if connection.process_instance_id.is_none() {
                if let Some(pid) = connection.pid {
                    connection.process_instance_id = self.resolver.lookup_active_by_pid(pid);
                }
            }
            if let Err(e) = self.store.upsert_connection(&connection) {
                tracing::warn!(error = %e, "upsert connection failed");
            }
        }
    }

    /// One scheduling tick: polls collectors whose interval has elapsed,
    /// drains ingestion into storage, persists snapshots/health, and prunes
    /// retention at most once per tick interval. Returns events ingested.
    pub fn tick(&mut self) -> usize {
        let now = ei_telemetry::now_ms();
        if now - self.last_process_poll >= self.config.process_poll_interval_ms as i64 {
            self.last_process_poll = now;
            // Split borrows: poll via a temporary take of events.
            let events = self.process.poll().unwrap_or_else(|e| {
                tracing::debug!(error = %e, "process collector poll");
                Vec::new()
            });
            self.submit_events(events);
            let health = self.process.health();
            let _ = self.store.record_health(&health);
            self.persist_processes();
            let mut etw = std::mem::replace(
                &mut self.etw,
                EtwCollector::new(self.host_id.clone(), ei_telemetry_etw::DEFAULT_SESSION_NAME),
            );
            self.poll_collector(&mut etw);
            self.etw = etw;
        }
        if now - self.last_network_poll >= self.config.network_poll_interval_ms as i64 {
            self.last_network_poll = now;
            let events = self.network.poll().unwrap_or_else(|e| {
                tracing::debug!(error = %e, "network collector poll");
                Vec::new()
            });
            self.submit_events(events);
            let health = self.network.health();
            let _ = self.store.record_health(&health);
            self.persist_connections();
            let mut wfp = std::mem::replace(
                &mut self.wfp,
                WfpCollector::new(self.host_id.clone(), self.config.wfp_observation_enabled),
            );
            self.poll_collector(&mut wfp);
            self.wfp = wfp;
            let mut sysmon = std::mem::replace(
                &mut self.sysmon,
                SysmonCollector::new(self.host_id.clone(), self.config.sysmon_enabled),
            );
            self.poll_collector(&mut sysmon);
            self.sysmon = sysmon;
            let mut packet = std::mem::replace(
                &mut self.packet,
                PacketCollector::new(
                    self.host_id.clone(),
                    self.config.packet_capture_enabled,
                    PathBuf::from(&self.config.data_dir)
                        .join(ei_telemetry_packet::DEFAULT_CAPTURE_FILE),
                ),
            );
            self.poll_collector(&mut packet);
            self.packet = packet;
            if let Some(file) = &mut self.file {
                let events = file.poll();
                self.submit_events(events);
            }
            if let Some(registry) = &mut self.registry {
                let events = registry.poll();
                self.submit_events(events);
            }
            let events = self.system.poll();
            self.submit_events(events);
        }
        // Retention prune: hourly at most (interval derived from config
        // retention is overkill; a fixed cadence with named constant).
        const PRUNE_INTERVAL_MS: i64 = 60 * 60 * 1000;
        if now - self.last_prune >= PRUNE_INTERVAL_MS {
            self.last_prune = now;
            if let Err(e) = self.store.prune_retention(self.config.retention_days, now) {
                tracing::warn!(error = %e, "retention prune failed");
            }
        }
        match self.ingestion.drain_into(&self.store) {
            Ok(stats) => stats.inserted,
            Err(e) => {
                tracing::warn!(error = %e, "ingestion drain failed; buffer retained");
                0
            }
        }
    }

    /// Blocking poll loop for the service host. Sleeps the shorter poll
    /// interval between ticks; stops promptly when `stop` is set.
    pub fn run_loop(&mut self, stop: Arc<AtomicBool>) {
        let interval = Duration::from_millis(
            self.config
                .process_poll_interval_ms
                .min(self.config.network_poll_interval_ms)
                .max(50),
        );
        while !stop.load(Ordering::SeqCst) {
            self.tick();
            // Sleep in slices so shutdown is not delayed by a full interval.
            let slice = Duration::from_millis(50);
            let mut slept = Duration::ZERO;
            while slept < interval && !stop.load(Ordering::SeqCst) {
                std::thread::sleep(slice);
                slept += slice;
            }
        }
        // Final drain so shutdown does not lose buffered events.
        let _ = self.ingestion.drain_into(&self.store);
        self.etw.stop();
        self.wfp.stop();
    }

    /// Aggregated collector health, including file/registry/system status
    /// that does not flow through the Collector trait.
    pub fn health(&self) -> Vec<CollectorHealth> {
        let mut out = vec![
            self.process.health(),
            self.etw.health(),
            self.network.health(),
            self.wfp.health(),
            self.packet.health(),
            self.sysmon.health(),
        ];
        out.push(CollectorHealth {
            collector_id: "file.watcher".into(),
            status: if self.file.is_some() {
                "healthy".into()
            } else if self.config.file_watch_paths.is_empty() {
                "disabled".into()
            } else {
                "error".into()
            },
            last_event_at: None,
            events_total: 0,
            events_lost: 0,
            message: Some(self.file_status.clone()),
        });
        out.push(CollectorHealth {
            collector_id: "registry.watcher".into(),
            status: match &self.registry {
                None => "disabled".into(),
                Some(r) => match r.availability() {
                    ei_file_intelligence::CollectorAvailability::Available => "healthy".into(),
                    ei_file_intelligence::CollectorAvailability::Unavailable => {
                        "unavailable".into()
                    }
                },
            },
            last_event_at: None,
            events_total: 0,
            events_lost: 0,
            message: Some(match &self.registry {
                None => "registry watching requires deep/forensic profile".into(),
                Some(r) => r.status_detail.clone(),
            }),
        });
        out.push(CollectorHealth {
            collector_id: "system.scm".into(),
            status: match self.system.availability() {
                ei_system_intelligence::CollectorAvailability::Available => "healthy".into(),
                ei_system_intelligence::CollectorAvailability::Unavailable => "unavailable".into(),
            },
            last_event_at: None,
            events_total: 0,
            events_lost: 0,
            message: Some(self.system.status_detail.clone()),
        });
        out
    }

    pub fn health_response(&self) -> HealthResponse {
        let health = self.health();
        let degraded = health
            .iter()
            .any(|h| matches!(h.status.as_str(), "degraded" | "error" | "failed"));
        HealthResponse {
            status: if degraded { "degraded" } else { "ok" }.to_string(),
            collectors_json: serde_json::to_string(&health).unwrap_or_else(|_| "[]".into()),
        }
    }

    fn limit(request: &QueryRequest) -> usize {
        if request.limit == 0 {
            DEFAULT_QUERY_LIMIT
        } else {
            (request.limit as usize).min(MAX_QUERY_LIMIT)
        }
    }

    /// Bounds one list response and returns honest page metadata. A
    /// truncated list is always labelled with the pre-limit total; the UI
    /// must never present a page as the complete set.
    fn page<T>(items: Vec<T>, limit: usize) -> (Vec<T>, Value) {
        let total = items.len();
        let page: Vec<T> = items.into_iter().take(limit).collect();
        let returned = page.len();
        (
            page,
            json!({
                "total": total,
                "returned": returned,
                "limit": limit,
                "truncated": returned < total,
            }),
        )
    }

    fn events_json(&self, filter: EventFilter) -> Value {
        let limit = filter.limit.unwrap_or(DEFAULT_QUERY_LIMIT);
        match self.store.query_events(&filter) {
            Ok(events) => {
                let returned = events.len();
                json!({
                    "events": events,
                    "page": {
                        "returned": returned,
                        "limit": limit,
                        // The store query is limit-bounded; reaching the
                        // limit may mean older/newer rows exist beyond it.
                        "limit_reached": returned >= limit,
                        "truncated": returned >= limit,
                    }
                })
            }
            Err(e) => json!({"events": [], "error": e.to_string()}),
        }
    }

    /// `graph_neighborhood` (graph-first plan §8): builds the endpoint
    /// graph from stored processes/connections, live service inventory
    /// and observed file activities, then answers the bounded typed
    /// neighborhood query. Unknown centers and unknown filter kinds
    /// are honest errors, never empty-but-successful payloads.
    fn graph_neighborhood_payload(&self, request: &QueryRequest) -> Result<Value, String> {
        let mut relationship_kinds = Vec::new();
        for kind in &request.relationship_kinds {
            relationship_kinds.push(
                GraphRelationshipKind::parse(kind)
                    .ok_or_else(|| format!("unknown relationship kind {kind:?}"))?,
            );
        }
        let mut entity_kinds = Vec::new();
        for kind in &request.entity_kinds {
            entity_kinds.push(
                GraphEntityKind::parse(kind)
                    .ok_or_else(|| format!("unknown entity kind {kind:?}"))?,
            );
        }
        let at_ms = (request.at_ms > 0).then_some(request.at_ms);
        let generated_at = ei_telemetry::now_ms();

        let processes = self.store.list_process_instances(false).unwrap_or_default();
        let connections = self.store.list_connections(None).unwrap_or_default();
        let services_available =
            self.system.availability() == ei_system_intelligence::CollectorAvailability::Available;
        let services = self
            .system
            .inventory()
            .into_iter()
            .map(|service| ei_graph_engine::ServiceGraphInput {
                entity_kind: if service.kind == ei_system_intelligence::ServiceKind::Win32Service {
                    ei_common::entity_kinds::SERVICE.to_string()
                } else {
                    ei_common::entity_kinds::DRIVER.to_string()
                },
                state: serde_json::to_value(service.state)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_else(|| "unknown".to_string()),
                start_type: serde_json::to_value(service.start_type)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_else(|| "unknown".to_string()),
                name: service.name,
                display_name: service.display_name,
                pid: service.pid,
                binary_path: service.binary_path,
                dependencies: service.dependencies,
            })
            .collect();

        // File entities come from observed file-activity events (the
        // watcher attributes no PID, so these stay unattributed unless
        // a future collector records reliable attribution) plus any
        // persisted file_activities records.
        let mut files: Vec<ei_graph_engine::FileGraphInput> = Vec::new();
        let mut push_file = |activity: &ei_file_intelligence::FileActivity,
                             associated: Option<String>,
                             attribution: ei_common::Attribution| {
            files.push(ei_graph_engine::FileGraphInput {
                path: activity.path.clone(),
                action: serde_json::to_value(activity.action)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_else(|| "modified".to_string()),
                size_bytes: activity.size_bytes,
                modified_at_ms: activity.modified_at_ms,
                observed_at_ms: activity.observed_at_ms,
                associated_process_instance_id: associated
                    .or_else(|| activity.associated_process_instance_id.clone()),
                attribution,
            });
        };
        for event_type in [
            ei_common::event_types::FILE_CREATED,
            ei_common::event_types::FILE_MODIFIED,
            ei_common::event_types::FILE_DELETED,
            ei_common::event_types::FILE_RENAMED,
            ei_common::event_types::FILE_METADATA_CHANGED,
            ei_common::event_types::FILE_INVENTORIED,
        ] {
            let events = self
                .store
                .query_events(&EventFilter {
                    until_ms: at_ms,
                    event_type: Some(event_type.to_string()),
                    limit: Some(MAX_QUERY_LIMIT),
                    newest_first: true,
                    ..Default::default()
                })
                .unwrap_or_default();
            for event in events {
                if let Ok(activity) =
                    serde_json::from_value::<ei_file_intelligence::FileActivity>(event.payload)
                {
                    push_file(&activity, event.process_instance_id, event.attribution);
                }
            }
        }
        for record in self
            .store
            .list_records("file_activities")
            .unwrap_or_default()
        {
            if let Ok(activity) =
                serde_json::from_value::<ei_file_intelligence::FileActivity>(record)
            {
                if at_ms.is_none_or(|at| activity.observed_at_ms <= at) {
                    push_file(&activity, None, ei_common::Attribution::Unknown);
                }
            }
        }

        let graph = ei_graph_engine::build_endpoint_graph(&ei_graph_engine::EndpointGraphInputs {
            host_id: self.host_id.clone(),
            processes,
            connections,
            services,
            services_available,
            services_status_detail: self.system.status_detail.clone(),
            files,
            files_status_detail: self.file_status.clone(),
            generated_at_ms: generated_at,
        });
        let neighborhood = graph
            .neighborhood(
                &GraphNeighborhoodRequest {
                    center_entity_id: request.center_entity_id.clone(),
                    depth: request.depth,
                    relationship_kinds,
                    entity_kinds,
                    at_ms,
                    // The generic query limit doubles as the neighbor
                    // limit; 0 selects the graph default, and the graph
                    // contract hard-caps it (see ei-common graph.rs).
                    limit: request.limit as usize,
                },
                generated_at,
            )
            .map_err(|e| e.to_string())?;
        serde_json::to_value(neighborhood).map_err(|e| e.to_string())
    }

    /// Answer one IPC query. Authorization is checked here as well as at
    /// the transport, so no caller can bypass it by construction.
    pub fn handle_query(&mut self, request: &QueryRequest, role: Role) -> QueryResponse {
        let fail = |error: String| QueryResponse {
            request_id: request.request_id.clone(),
            ok: false,
            error,
            payload_json: "{}".into(),
        };
        if !authorize(role, operations::QUERY) {
            return fail("not authorized for query".into());
        }
        if !ei_ipc_server::is_valid_query_kind(&request.kind) {
            return fail(format!("unknown query kind {:?}", request.kind));
        }
        let limit = Self::limit(request);
        let payload = match request.kind.as_str() {
            query_kinds::STATUS => json!({
                "host_id": self.host_id,
                "started_at": self.started_at,
                "profile": self.config.profile,
                "control_enabled": self.config.control_enabled,
                "wfp_observation_enabled": self.config.wfp_observation_enabled,
                "packet_capture_enabled": self.config.packet_capture_enabled,
                "packet_capturing": self.packet.is_capturing(),
                "sysmon_enabled": self.config.sysmon_enabled,
                "ai_cloud_enabled": self.config.ai_cloud_enabled,
                "collectors": self.health(),
                "ingestion": self.ingestion.stats(),
                "event_count": self.store.count_events().unwrap_or(0),
            }),
            query_kinds::TOPOLOGY => {
                let processes = self.store.list_process_instances(true).unwrap_or_default();
                let connections = self.store.list_connections(None).unwrap_or_default();
                let graph = ei_graph_engine::build_process_topology(&processes, &connections);
                // Topology is not semantically truncated: chunked IPC
                // transport carries the complete graph, while entity
                // attributes are summaries (full records are below).
                json!({
                    "entities": graph.entities.values().collect::<Vec<_>>(),
                    "relationships": graph.relationships,
                    "counts": {
                        "processes": processes.len(),
                        "connections": connections.len(),
                        "entities": graph.entities.len(),
                        "relationships": graph.relationships.len(),
                    },
                    "truncated": false,
                    "generated_at": ei_telemetry::now_ms(),
                    "processes": processes,
                    "connections": connections,
                })
            }
            query_kinds::PROCESS_DETAILS => {
                if request.process_instance_id.is_empty() {
                    return fail("process_details requires process_instance_id".into());
                }
                match self
                    .store
                    .get_process_instance(&request.process_instance_id)
                {
                    Ok(Some(process)) => {
                        let (connections, connections_page) = Self::page(
                            self.store
                                .list_connections(Some(&request.process_instance_id))
                                .unwrap_or_default(),
                            limit,
                        );
                        let events = self.events_json(EventFilter {
                            process_instance_id: Some(request.process_instance_id.clone()),
                            limit: Some(limit),
                            ..Default::default()
                        });
                        json!({
                            "process": process,
                            "connections": connections,
                            "connections_page": connections_page,
                            "events": events["events"],
                            "events_page": events["page"],
                        })
                    }
                    Ok(None) => return fail("process instance not found".into()),
                    Err(e) => return fail(e.to_string()),
                }
            }
            query_kinds::TIMELINE => self.events_json(EventFilter {
                since_ms: (request.since_ms > 0).then_some(request.since_ms),
                until_ms: (request.until_ms > 0).then_some(request.until_ms),
                process_instance_id: (!request.process_instance_id.is_empty())
                    .then(|| request.process_instance_id.clone()),
                limit: Some(limit),
                ..Default::default()
            }),
            query_kinds::CONNECTIONS => {
                let connections = self
                    .store
                    .list_connections(
                        (!request.process_instance_id.is_empty())
                            .then_some(request.process_instance_id.as_str()),
                    )
                    .unwrap_or_default();
                let (connections, page) = Self::page(connections, limit);
                json!({"connections": connections, "page": page})
            }
            query_kinds::FILES => {
                let (records, page) = Self::page(
                    self.store
                        .list_records("file_activities")
                        .unwrap_or_default(),
                    limit,
                );
                let events = self.events_json(EventFilter {
                    event_type: Some("file.created".into()),
                    limit: Some(limit),
                    ..Default::default()
                });
                json!({
                    "records": records,
                    "page": page,
                    "events": events["events"],
                    "events_page": events["page"],
                    "watch_paths": self.config.file_watch_paths,
                    "status": self.file_status,
                })
            }
            query_kinds::REGISTRY => {
                let (records, page) = Self::page(
                    self.store.list_records("registry").unwrap_or_default(),
                    limit,
                );
                json!({
                    "records": records,
                    "page": page,
                    "watched_keys": if self.registry.is_some() { REGISTRY_WATCH_KEYS.to_vec() } else { Vec::new() },
                    "profile": self.config.profile,
                })
            }
            query_kinds::SERVICES => {
                let (inventory, page) = Self::page(self.system.inventory(), limit);
                json!({
                    "services": inventory,
                    "page": page,
                    "availability": format!("{:?}", self.system.availability()).to_ascii_lowercase(),
                    "status": self.system.status_detail,
                })
            }
            query_kinds::RESOURCES => {
                let processes = self.process.latest_instances();
                let total_cpu: f64 = processes.iter().map(|p| p.cpu_percent).sum();
                let total_memory: u64 = processes.iter().map(|p| p.memory_bytes).sum();
                let mut sorted: Vec<_> = processes.to_vec();
                sorted.sort_by(|a, b| {
                    b.cpu_percent
                        .partial_cmp(&a.cpu_percent)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let top_processes: Vec<_> = sorted.into_iter().take(limit.min(50)).collect();
                json!({
                    "process_count": processes.len(),
                    "total_cpu_percent": total_cpu,
                    "total_memory_bytes": total_memory,
                    "system": self.system.snapshot(),
                    "top_processes": top_processes,
                })
            }
            query_kinds::DETECTIONS => {
                // Evaluate recent events against stored baselines and merge
                // with persisted detections; evaluation is read-only here.
                let events = self
                    .store
                    .query_events(&EventFilter {
                        limit: Some(limit),
                        ..Default::default()
                    })
                    .unwrap_or_default();
                let detections = ei_detection_engine::evaluate(
                    &events,
                    &std::collections::HashMap::new(),
                    &ei_detection_engine::DetectionConfig::default(),
                );
                let (detections, detections_page) = Self::page(detections, limit);
                let (stored, stored_page) = Self::page(
                    self.store.list_records("detections").unwrap_or_default(),
                    limit,
                );
                json!({
                    "detections": detections,
                    "page": detections_page,
                    "stored": stored,
                    "stored_page": stored_page,
                })
            }
            query_kinds::INVESTIGATIONS => {
                let (investigations, page) = Self::page(
                    self.store
                        .list_records("investigations")
                        .unwrap_or_default(),
                    limit,
                );
                json!({"investigations": investigations, "page": page})
            }
            query_kinds::AI_STATUS => json!({
                "local_endpoint": self.config.ai_local_endpoint,
                "cloud_enabled": self.config.ai_cloud_enabled,
                "cloud_endpoint_configured": !self.config.ai_cloud_endpoint.is_empty(),
                "note": "raw telemetry is never sent to cloud AI without explicit consent",
            }),
            query_kinds::POLICIES => match self.control.list_policies(&self.store) {
                Ok(policies) => {
                    let (policies, page) = Self::page(policies, limit);
                    json!({
                        "policies": policies,
                        "page": page,
                        "control_enabled": self.control.is_enabled()
                    })
                }
                Err(e) => return fail(e.to_string()),
            },
            query_kinds::GRAPH_NEIGHBORHOOD => match self.graph_neighborhood_payload(request) {
                Ok(payload) => payload,
                Err(error) => return fail(error),
            },
            query_kinds::SEARCH => {
                let needle = request.search.to_ascii_lowercase();
                if needle.is_empty() {
                    return fail("search requires a search term".into());
                }
                let processes: Vec<_> = self
                    .store
                    .list_process_instances(false)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|p| {
                        p.name.to_ascii_lowercase().contains(&needle)
                            || p.path
                                .as_deref()
                                .unwrap_or("")
                                .to_ascii_lowercase()
                                .contains(&needle)
                    })
                    .collect();
                let (processes, processes_page) = Self::page(processes, limit);
                let events = self
                    .store
                    .query_events(&EventFilter {
                        limit: Some(MAX_QUERY_LIMIT),
                        ..Default::default()
                    })
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|e| {
                        e.event_type.to_ascii_lowercase().contains(&needle)
                            || e.entity_id.to_ascii_lowercase().contains(&needle)
                            || e.payload.to_string().to_ascii_lowercase().contains(&needle)
                    })
                    .collect::<Vec<_>>();
                let (events, events_page) = Self::page(events, limit);
                json!({
                    "processes": processes,
                    "processes_page": processes_page,
                    "events": events,
                    "events_page": events_page,
                })
            }
            _ => return fail(format!("unhandled query kind {:?}", request.kind)),
        };
        QueryResponse {
            request_id: request.request_id.clone(),
            ok: true,
            error: String::new(),
            payload_json: payload.to_string(),
        }
    }

    /// Events after a replay cursor (last seen event_id) for subscribe.
    /// Unknown cursor replays from the most recent page rather than
    /// failing the subscription.
    pub fn events_since(&self, cursor_event_id: &str, limit: usize) -> Vec<EventEnvelope> {
        let events = self
            .store
            .query_events(&EventFilter {
                limit: Some(MAX_QUERY_LIMIT),
                ..Default::default()
            })
            .unwrap_or_default();
        if cursor_event_id.is_empty() {
            return Vec::new();
        }
        match events.iter().position(|e| e.event_id == cursor_event_id) {
            Some(pos) => events.into_iter().skip(pos + 1).take(limit).collect(),
            None => events
                .into_iter()
                .rev()
                .take(limit)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect(),
        }
    }

    /// Handle one control request. Admin role + control_enabled + approval
    /// tokens are all enforced in the control engine; this layer only maps
    /// actions and never bypasses those gates.
    pub fn handle_control(
        &mut self,
        request: &ControlRequest,
        role: Role,
        actor: &str,
    ) -> ControlResponse {
        let fail = |error: String| ControlResponse {
            request_id: request.request_id.clone(),
            ok: false,
            error,
            result_json: "{}".into(),
        };
        if !authorize(role, operations::CONTROL) {
            return fail("control actions require the admin role".into());
        }
        let params: Value = serde_json::from_str(&request.params_json).unwrap_or(json!({}));
        let str_param = |key: &str| params.get(key).and_then(|v| v.as_str()).unwrap_or("");
        let result: Result<Value, String> = (|| {
            match request.action.as_str() {
                "policy_create" => {
                    let action = PolicyAction::parse(str_param("action"))
                        .ok_or("action must be allow or block")?;
                    let mut policy = Policy::new(str_param("name"), action);
                    policy.process_path = params
                        .get("process_path")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    policy.remote_addr = params
                        .get("remote_addr")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    policy.remote_port = params
                        .get("remote_port")
                        .and_then(|v| v.as_u64())
                        .map(|p| p as u16);
                    policy.protocol = params
                        .get("protocol")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let created = self
                        .control
                        .create_policy(&self.store, actor, policy)
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"policy": created}))
                }
                "policy_approve" => {
                    let policy = self
                        .control
                        .approve_policy(&self.store, actor, str_param("policy_id"))
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"policy": policy}))
                }
                "policy_reject" => {
                    let policy = self
                        .control
                        .reject_policy(&self.store, actor, str_param("policy_id"))
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"policy": policy}))
                }
                "approval_request" => {
                    let token = self
                        .control
                        .request_approval(
                            &self.store,
                            actor,
                            str_param("kind"),
                            str_param("subject_id"),
                        )
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"approval_token": token}))
                }
                "policy_apply" => {
                    let policy = self
                        .control
                        .apply_policy(
                            &self.store,
                            actor,
                            str_param("policy_id"),
                            &request.approval_token,
                        )
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"policy": policy}))
                }
                "policy_rollback" => {
                    let policy = self
                        .control
                        .rollback_policy(&self.store, actor, str_param("policy_id"))
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"policy": policy}))
                }
                "terminate_process" => {
                    let pid = params
                        .get("pid")
                        .and_then(|v| v.as_u64())
                        .ok_or("pid is required")? as u32;
                    self.control
                        .terminate_process(&self.store, actor, pid, &request.approval_token)
                        .map_err(|e| e.to_string())?;
                    Ok(json!({"terminated_pid": pid}))
                }
                "packet_capture_start" => {
                    // Approval token is the explicit approval; config +
                    // forensic profile were already enforced at startup.
                    if request.approval_token.is_empty() {
                        return Err("packet capture requires an approval token".into());
                    }
                    self.packet.start_capture(true).map_err(|e| e.to_string())?;
                    let _ = self.store.audit(
                        actor,
                        "packet_capture.started",
                        &json!({"capture_file": self.packet.capture_path().to_string_lossy()}),
                    );
                    Ok(json!({"capturing": true}))
                }
                "packet_capture_stop" => {
                    let counters = self.packet.stop_capture().map_err(|e| e.to_string())?;
                    let _ = self.store.audit(
                        actor,
                        "packet_capture.stopped",
                        &json!({"packets_captured": counters.packets_captured}),
                    );
                    Ok(json!({"counters": counters}))
                }
                other => Err(format!("unknown control action {other:?}")),
            }
        })();
        match result {
            Ok(value) => ControlResponse {
                request_id: request.request_id.clone(),
                ok: true,
                error: String::new(),
                result_json: value.to_string(),
            },
            Err(error) => fail(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime() -> AgentRuntime {
        let config = AppConfig {
            data_dir: std::env::temp_dir()
                .join("ei-runtime-test")
                .to_string_lossy()
                .into_owned(),
            database_path: ":memory:".into(),
            ..Default::default()
        };
        AgentRuntime::with_store(config, EventStore::open_in_memory().unwrap()).unwrap()
    }

    fn query(kind: &str) -> QueryRequest {
        QueryRequest {
            request_id: "r1".into(),
            kind: kind.into(),
            process_instance_id: String::new(),
            since_ms: 0,
            until_ms: 0,
            limit: 0,
            search: String::new(),
            center_entity_id: String::new(),
            depth: 0,
            relationship_kinds: Vec::new(),
            entity_kinds: Vec::new(),
            at_ms: 0,
        }
    }

    #[test]
    fn status_and_health_are_honest() {
        let mut rt = runtime();
        let response = rt.handle_query(&query(query_kinds::STATUS), Role::Reader);
        assert!(response.ok, "{}", response.error);
        let payload: Value = serde_json::from_str(&response.payload_json).unwrap();
        assert_eq!(payload["control_enabled"], false);
        let collectors = payload["collectors"].as_array().unwrap();
        // WFP/packet/sysmon are disabled by default and must say so.
        for id in ["network.wfp", "network.packet", "sysmon.operational"] {
            let entry = collectors
                .iter()
                .find(|c| c["collector_id"] == id)
                .unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(entry["status"], "disabled", "{id}");
        }
        let health = rt.health_response();
        assert!(health.status == "ok" || health.status == "degraded");
    }

    #[test]
    fn all_query_kinds_answer() {
        let mut rt = runtime();
        for kind in ei_ipc_server::QUERY_KINDS {
            let mut request = query(kind);
            request.search = "test".into();
            request.process_instance_id = "missing".into();
            let response = rt.handle_query(&request, Role::Reader);
            // process_details with a missing id is an honest error; every
            // other kind must answer with a payload.
            if *kind == query_kinds::PROCESS_DETAILS {
                assert!(!response.ok);
            } else {
                assert!(response.ok, "{kind}: {}", response.error);
                assert!(serde_json::from_str::<Value>(&response.payload_json).is_ok());
            }
        }
        let bad = rt.handle_query(&query("nope"), Role::Reader);
        assert!(!bad.ok);
    }

    #[test]
    fn graph_neighborhood_answers_and_errors_honestly() {
        let mut rt = runtime();
        let root = rt.handle_query(&query(query_kinds::GRAPH_NEIGHBORHOOD), Role::Reader);
        assert!(root.ok, "{}", root.error);
        let payload: Value = serde_json::from_str(&root.payload_json).unwrap();
        assert_eq!(payload["center"]["kind"], "host");
        assert_eq!(payload["truncated"], false);
        let groups: Vec<&str> = payload["entities"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|e| e["id"].as_str())
            .collect();
        assert!(groups.contains(&"group:processes"), "{groups:?}");

        let mut unknown = query(query_kinds::GRAPH_NEIGHBORHOOD);
        unknown.center_entity_id = "proc-nope".into();
        let response = rt.handle_query(&unknown, Role::Reader);
        assert!(!response.ok);
        assert!(response.error.contains("unknown graph entity"));

        let mut bad_filter = query(query_kinds::GRAPH_NEIGHBORHOOD);
        bad_filter.entity_kinds = vec!["nonsense".into()];
        assert!(!rt.handle_query(&bad_filter, Role::Reader).ok);
    }

    #[test]
    fn graph_neighborhood_bounded_and_chunked_at_2500_processes() {
        // Realistic scale (alpha.3 lesson): 2,500 processes must not
        // produce an unbounded neighborhood, and the bounded response
        // must survive protocol-v2 chunked assembly under a small
        // frame cap.
        const SYNTHETIC_PROCESS_COUNT: usize = 2_500;
        const SMALL_FRAME_BYTES: usize = 64 * 1024;
        let mut rt = runtime();
        for index in 0..SYNTHETIC_PROCESS_COUNT {
            let mut process = ei_common::ProcessInstance::new(
                format!("synthetic-process-{index}"),
                100_000 + index as u32,
                format!("synthetic-{index}.exe"),
                1_700_000_000_000 + index as i64,
            );
            process.parent_instance_id = (index > 0).then(|| "synthetic-process-0".to_string());
            rt.store().upsert_process_instance(&process).unwrap();
        }
        let mut request = query(query_kinds::GRAPH_NEIGHBORHOOD);
        request.center_entity_id = "group:processes".into();
        let response = rt.handle_query(&request, Role::Reader);
        assert!(response.ok, "{}", response.error);
        let payload: Value = serde_json::from_str(&response.payload_json).unwrap();
        assert_eq!(
            payload["entities"].as_array().unwrap().len(),
            ei_common::DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT
        );
        assert_eq!(payload["truncated"], true);
        assert_eq!(
            payload["counts"]["total_neighbors"],
            SYNTHETIC_PROCESS_COUNT + 1
        );
        assert_eq!(payload["center"]["member_count"], SYNTHETIC_PROCESS_COUNT);

        let frames = ei_ipc_server::encode_message_chunks(
            ei_ipc_server::message_kinds::QUERY_RESPONSE,
            &response,
            SMALL_FRAME_BYTES,
            ei_ipc_server::DEFAULT_MAX_RESPONSE_BYTES,
        )
        .unwrap();
        assert!(frames.len() > 1, "small frame cap must force chunking");
        let wire: Vec<u8> = frames.concat();
        let mut cursor = std::io::Cursor::new(wire);
        let assembled = ei_ipc_server::read_message_assembled(
            &mut cursor,
            SMALL_FRAME_BYTES,
            ei_ipc_server::DEFAULT_MAX_RESPONSE_BYTES,
        )
        .unwrap()
        .unwrap();
        let decoded: QueryResponse = ei_ipc_server::decode_payload(&assembled).unwrap();
        assert_eq!(decoded, response);
    }

    #[test]
    fn control_requires_admin_and_enablement() {
        let mut rt = runtime();
        let request = ControlRequest {
            request_id: "c1".into(),
            action: "terminate_process".into(),
            params_json: json!({"pid": 1234}).to_string(),
            approval_token: "tok".into(),
        };
        // Reader cannot control at all.
        assert!(!rt.handle_control(&request, Role::Reader, "reader").ok);
        // Admin still blocked because control_enabled=false by default.
        let response = rt.handle_control(&request, Role::Admin, "admin");
        assert!(!response.ok);
        assert!(response.error.contains("disabled"), "{}", response.error);
    }

    #[test]
    fn tick_does_not_fabricate_on_linux() {
        let mut rt = runtime();
        rt.tick();
        // Process/network collectors are unavailable here; no process rows
        // may appear out of thin air.
        #[cfg(not(windows))]
        assert!(rt.store().list_process_instances(true).unwrap().is_empty());
    }
}
