//! End-to-end named-pipe smoke test (Windows only): starts the real
//! service binary in console mode and drives it through the exact
//! ei-ipc-server PipeClient the desktop shell ships — same SQOS pipe
//! flags, same handshake, one persistent mutex-serialized connection,
//! and the same sequential query fan-out the UI refresh performs.
//!
//! This path shipped broken three times because it was not exercised
//! end to end: alpha loaded the Vite devUrl, alpha.1 impersonated
//! before reading pipe data (client os error 233), and alpha.2 opened
//! a fresh one-query connection per UI query, so every normal client
//! close surfaced server-side as ERROR_BROKEN_PIPE and overlapping
//! refreshes became an authenticate/broken-pipe burst. The log
//! assertions below (exactly one authentication, no frame errors)
//! fail on that alpha.2 lifecycle. Alpha.3 then failed on Abdullah's real
//! machine because its topology response was ~5.8 MiB against a 4 MiB
//! single-frame cap; this test seeds synthetic data that forces assembled
//! responses above that old cap through the same refresh cycle.
#![cfg(windows)]

use ei_common::{
    Attribution, ConnectionRecord, EventEnvelope, ProcessInstance, DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT,
};
use ei_configuration::{
    DEFAULT_IPC_MAX_MESSAGE_BYTES, DEFAULT_IPC_MAX_RESPONSE_BYTES,
    DEFAULT_IPC_RECONNECT_INITIAL_DELAY_MS, DEFAULT_IPC_RECONNECT_MAX_DELAY_MS,
};
use ei_ipc_server::{
    message_kinds, query_kinds, PipeClient, PipeClientSettings, QueryRequest, QueryResponse,
};
use ei_storage_sqlite::EventStore;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const STARTUP_RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// Matches the desktop shell's handshake client name.
const DESKTOP_CLIENT_NAME: &str = "endpoint-intelligence-desktop";
/// Synthetic rows seeded before service start. Counts/detail sizes are
/// chosen so topology and timeline assembled payloads exceed the old
/// 4 MiB single-frame cap even after entity-attribute trimming, while
/// remaining far below the 64 MiB assembled-response cap.
const SYNTHETIC_PROCESS_COUNT: usize = 2_500;
const SYNTHETIC_CONNECTION_COUNT: usize = 2_500;
const SYNTHETIC_EVENT_COUNT: usize = 600;
const SYNTHETIC_RECORD_COUNT: usize = 750;
const SYNTHETIC_PROCESS_DETAIL_BYTES: usize = 512;
const SYNTHETIC_EVENT_DETAIL_BYTES: usize = 16_384;
const SYNTHETIC_RECORD_DETAIL_BYTES: usize = 4_096;
/// Query kinds one UI refresh issues after the status gate, in order.
const REFRESH_QUERY_KINDS: &[&str] = &[
    query_kinds::TOPOLOGY,
    query_kinds::TIMELINE,
    query_kinds::CONNECTIONS,
    query_kinds::FILES,
    query_kinds::REGISTRY,
    query_kinds::SERVICES,
    query_kinds::RESOURCES,
    query_kinds::DETECTIONS,
    query_kinds::INVESTIGATIONS,
    query_kinds::AI_STATUS,
    query_kinds::POLICIES,
];

struct ServiceGuard(Child);
impl Drop for ServiceGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn query(client: &mut PipeClient, request_id: &str, kind: &str) -> QueryResponse {
    query_with_instance(client, request_id, kind, "")
}

fn query_with_instance(
    client: &mut PipeClient,
    request_id: &str,
    kind: &str,
    process_instance_id: &str,
) -> QueryResponse {
    let response: QueryResponse = client
        .request(
            message_kinds::QUERY_REQUEST,
            &QueryRequest {
                request_id: request_id.to_string(),
                kind: kind.to_string(),
                process_instance_id: process_instance_id.to_string(),
                since_ms: 0,
                until_ms: 0,
                limit: 0,
                search: String::new(),
                center_entity_id: String::new(),
                depth: 0,
                relationship_kinds: Vec::new(),
                entity_kinds: Vec::new(),
                at_ms: 0,
            },
            message_kinds::QUERY_RESPONSE,
        )
        .unwrap_or_else(|err| panic!("{kind} query over persistent pipe failed: {err}"));
    assert_eq!(response.request_id, request_id, "{kind} request id echo");
    assert!(response.ok, "{kind} query failed: {}", response.error);
    let payload: serde_json::Value = serde_json::from_str(&response.payload_json)
        .unwrap_or_else(|err| panic!("{kind} payload is not JSON: {err}"));
    assert!(payload.is_object(), "{kind} payload must be a JSON object");
    response
}

fn graph_query(client: &mut PipeClient, request_id: &str, center_entity_id: &str) -> QueryResponse {
    let response: QueryResponse = client
        .request(
            message_kinds::QUERY_REQUEST,
            &QueryRequest {
                request_id: request_id.to_string(),
                kind: query_kinds::GRAPH_NEIGHBORHOOD.to_string(),
                process_instance_id: String::new(),
                since_ms: 0,
                until_ms: 0,
                limit: 0,
                search: String::new(),
                center_entity_id: center_entity_id.to_string(),
                depth: 0,
                relationship_kinds: Vec::new(),
                entity_kinds: Vec::new(),
                at_ms: 0,
            },
            message_kinds::QUERY_RESPONSE,
        )
        .unwrap_or_else(|err| panic!("graph_neighborhood over persistent pipe failed: {err}"));
    assert!(response.ok, "graph_neighborhood failed: {}", response.error);
    response
}

fn payload(response: &QueryResponse) -> serde_json::Value {
    serde_json::from_str(&response.payload_json).expect("query payload JSON")
}

fn seed_large_dataset(database_path: &std::path::Path) {
    let store = EventStore::open(database_path).expect("open synthetic store");
    let detail = "x".repeat(SYNTHETIC_PROCESS_DETAIL_BYTES);
    let event_detail = "y".repeat(SYNTHETIC_EVENT_DETAIL_BYTES);
    let record_detail = "z".repeat(SYNTHETIC_RECORD_DETAIL_BYTES);
    for index in 0..SYNTHETIC_PROCESS_COUNT {
        let instance_id = format!("synthetic-process-{index}");
        let mut process = ProcessInstance::new(
            &instance_id,
            100_000 + index as u32,
            format!("synthetic-{index}.exe"),
            1_700_000_000_000 + index as i64,
        );
        process.parent_instance_id = (index > 0).then(|| "synthetic-process-0".to_string());
        process.parent_pid = (index > 0).then_some(100_000);
        process.path = Some(format!(r"C:\Synthetic\{detail}\synthetic-{index}.exe"));
        process.command_line = Some(format!("synthetic-{index}.exe {detail}"));
        process.user = Some(r"SYNTHETIC\tester".to_string());
        process.image_hash = Some(format!("sha256:{detail}"));
        process.signer = Some("Synthetic Test Publisher".to_string());
        store
            .upsert_process_instance(&process)
            .expect("seed synthetic process");
    }
    for index in 0..SYNTHETIC_CONNECTION_COUNT {
        let mut connection = ConnectionRecord::new(
            format!("synthetic-connection-{index}"),
            "tcp",
            "192.0.2.10",
            10_000 + (index % 50_000) as u16,
        );
        connection.process_instance_id = Some(format!(
            "synthetic-process-{}",
            index % SYNTHETIC_PROCESS_COUNT
        ));
        connection.pid = Some(100_000 + (index % SYNTHETIC_PROCESS_COUNT) as u32);
        connection.remote_addr = Some(format!("198.51.100.{}", index % 250 + 1));
        connection.remote_port = Some(443);
        connection.state = "established".to_string();
        connection.first_seen = 1_700_000_100_000 + index as i64;
        connection.last_seen = connection.first_seen + 1;
        connection.attribution = Attribution::Exact;
        store
            .upsert_connection(&connection)
            .expect("seed synthetic connection");
    }
    // Recent timestamps: startup retention correctly prunes old events,
    // so historical synthetic events would not reach the timeline query.
    let event_base_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let events: Vec<EventEnvelope> = (0..SYNTHETIC_EVENT_COUNT)
        .map(|index| {
            let mut event = EventEnvelope::new(
                "synthetic.large",
                "synthetic",
                "smoke-test",
                "synthetic-host",
                "process_instance",
                format!("synthetic-process-{}", index % SYNTHETIC_PROCESS_COUNT),
                serde_json::json!({"detail": event_detail, "index": index}),
            );
            event.event_id = format!("synthetic-event-{index}");
            event.occurred_at = event_base_ms - (SYNTHETIC_EVENT_COUNT - index) as i64 * 1_000;
            event.observed_at = event.occurred_at;
            event.ingested_at = event.occurred_at;
            event
        })
        .collect();
    store.insert_events(&events).expect("seed synthetic events");
    for kind in [
        "file_activities",
        "registry",
        "detections",
        "investigations",
    ] {
        for index in 0..SYNTHETIC_RECORD_COUNT {
            store
                .put_record(
                    kind,
                    &format!("synthetic-{kind}-{index}"),
                    &serde_json::json!({
                        "id": format!("synthetic-{kind}-{index}"),
                        "detail": record_detail,
                        "index": index,
                    }),
                )
                .expect("seed synthetic record");
        }
    }
}

#[test]
fn console_service_desktop_client_refresh_over_persistent_pipe() {
    let unique = format!(
        "ei-smoke-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let pipe_name = format!(r"\\.\pipe\{unique}");
    let data_dir = std::env::temp_dir().join(&unique);
    std::fs::create_dir_all(&data_dir).expect("create temp data dir");
    let database_path = data_dir.join("endpoint-intelligence.db");
    seed_large_dataset(&database_path);
    let log_path = data_dir.join("service.log");
    let log_file = std::fs::File::create(&log_path).expect("create service log");
    let log_file_err = log_file.try_clone().expect("clone service log handle");

    let child = Command::new(env!("CARGO_BIN_EXE_endpoint-intelligence-service"))
        .arg("console")
        .env("EI_PIPE_NAME", &pipe_name)
        .env("EI_DATA_DIR", &data_dir)
        .env("EI_DATABASE_PATH", &database_path)
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_file_err))
        .spawn()
        .expect("spawn service console");
    let mut service = ServiceGuard(child);

    // The exact client the desktop shell constructs from AppConfig
    // defaults (pipe name overridden for test isolation).
    let mut client = PipeClient::new(PipeClientSettings {
        pipe_name: pipe_name.clone(),
        client_name: DESKTOP_CLIENT_NAME.to_string(),
        max_frame_bytes: DEFAULT_IPC_MAX_MESSAGE_BYTES,
        max_response_bytes: DEFAULT_IPC_MAX_RESPONSE_BYTES,
        reconnect_initial_delay: Duration::from_millis(DEFAULT_IPC_RECONNECT_INITIAL_DELAY_MS),
        reconnect_max_delay: Duration::from_millis(DEFAULT_IPC_RECONNECT_MAX_DELAY_MS),
    });

    // Wait for service startup (runtime/collector initialization precedes
    // the accept loop), then keep using the same client/connection. The
    // client's own reconnect backoff spaces failed attempts.
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let status = loop {
        match client.request::<QueryRequest, QueryResponse>(
            message_kinds::QUERY_REQUEST,
            &QueryRequest {
                request_id: "smoke-status".to_string(),
                kind: query_kinds::STATUS.to_string(),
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
            },
            message_kinds::QUERY_RESPONSE,
        ) {
            Ok(response) => break response,
            Err(err) => {
                if let Some(status) = service.0.try_wait().expect("poll service") {
                    panic!("service exited during startup with {status}; last IPC error: {err}");
                }
                assert!(
                    Instant::now() < deadline,
                    "service pipe {pipe_name} never answered status: {err}"
                );
                std::thread::sleep(STARTUP_RETRY_INTERVAL);
            }
        }
    };
    assert!(status.ok, "status query failed: {}", status.error);
    assert!(client.is_connected(), "client must hold its pipe open");
    let status_payload = payload(&status);
    assert!(
        status_payload.get("host_id").is_some(),
        "status payload must carry host_id: {status_payload}"
    );
    assert!(
        status_payload.get("collectors").is_some(),
        "status payload must carry collector health: {status_payload}"
    );

    // Two full UI refresh cycles on the one persistent connection.
    let mut process_instance_id = String::new();
    for cycle in 0..2 {
        for kind in REFRESH_QUERY_KINDS {
            let response = query(&mut client, &format!("smoke-{cycle}-{kind}"), kind);
            if matches!(*kind, query_kinds::TOPOLOGY | query_kinds::TIMELINE) {
                assert!(
                    response.payload_json.len() > DEFAULT_IPC_MAX_MESSAGE_BYTES,
                    "{kind} synthetic payload must exceed the old single-frame cap; got {} bytes",
                    response.payload_json.len()
                );
            }
            if *kind == query_kinds::TOPOLOGY {
                let topology = payload(&response);
                let processes = topology
                    .get("processes")
                    .and_then(serde_json::Value::as_array)
                    .expect("topology payload processes array");
                assert!(
                    processes.len() >= SYNTHETIC_PROCESS_COUNT,
                    "topology must contain the synthetic processes; got {}",
                    processes.len()
                );
                assert_eq!(topology["truncated"], false);
                assert!(
                    topology["counts"]["processes"].as_u64().unwrap_or(0)
                        >= SYNTHETIC_PROCESS_COUNT as u64,
                    "topology counts must report the complete process total"
                );
                process_instance_id = processes[0]
                    .get("instance_id")
                    .and_then(serde_json::Value::as_str)
                    .expect("topology process instance_id")
                    .to_string();
            }
        }
        assert!(
            client.is_connected(),
            "persistent pipe must survive refresh cycle {cycle}"
        );
    }

    // The details panel query the UI issues for the selected process.
    let details = query_with_instance(
        &mut client,
        "smoke-process-details",
        query_kinds::PROCESS_DETAILS,
        &process_instance_id,
    );
    assert!(
        payload(&details).get("process").is_some(),
        "process_details payload must carry the process record"
    );

    // Graph-first neighborhood at the same synthetic scale: the device
    // root is small, and expanding the Processes group is bounded by
    // the graph limit with honest truncation counts — never a
    // 2,500-node payload.
    let root = payload(&graph_query(&mut client, "smoke-graph-root", ""));
    assert_eq!(root["center"]["kind"], "host");
    let processes_group = root["entities"]
        .as_array()
        .expect("root entities")
        .iter()
        .find(|e| e["id"] == "group:processes")
        .expect("device root must carry the Processes group")
        .clone();
    assert!(
        processes_group["member_count"].as_u64().unwrap_or(0) >= SYNTHETIC_PROCESS_COUNT as u64,
        "Processes group must report the true member count"
    );
    let members = payload(&graph_query(
        &mut client,
        "smoke-graph-processes",
        "group:processes",
    ));
    assert_eq!(members["truncated"], true);
    assert_eq!(
        members["entities"]
            .as_array()
            .expect("member entities")
            .len(),
        DEFAULT_GRAPH_NEIGHBORHOOD_LIMIT
    );
    assert!(
        members["counts"]["total_neighbors"].as_u64().unwrap_or(0) > SYNTHETIC_PROCESS_COUNT as u64,
        "neighborhood counts must report the pre-limit total"
    );

    // Normal client shutdown must be a clean server-side disconnect, not
    // an ERROR_BROKEN_PIPE frame-error burst (the alpha.2 log pattern).
    client.disconnect();
    std::thread::sleep(STARTUP_RETRY_INTERVAL);
    drop(service);

    let log = std::fs::read_to_string(&log_path).expect("read service log");
    assert_eq!(
        log.matches("IPC client authenticated").count(),
        1,
        "persistent desktop client must authenticate exactly once; log:\n{log}"
    );
    assert!(
        !log.contains("IPC frame error"),
        "normal disconnect must not log frame errors; log:\n{log}"
    );
    assert!(
        !log.contains("pipe has been ended") && !log.contains("-2147024787"),
        "broken-pipe burst must not recur; log:\n{log}"
    );
    assert!(
        !log.contains("exceeds maximum") && !log.contains("IPC write failed"),
        "large synthetic responses must be chunked, not rejected; log:\n{log}"
    );
}
