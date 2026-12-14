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
//! fail on that alpha.2 lifecycle.
#![cfg(windows)]

use ei_configuration::{
    DEFAULT_IPC_MAX_MESSAGE_BYTES, DEFAULT_IPC_RECONNECT_INITIAL_DELAY_MS,
    DEFAULT_IPC_RECONNECT_MAX_DELAY_MS,
};
use ei_ipc_server::{
    message_kinds, query_kinds, PipeClient, PipeClientSettings, QueryRequest, QueryResponse,
};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const STARTUP_RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// Matches the desktop shell's handshake client name.
const DESKTOP_CLIENT_NAME: &str = "endpoint-intelligence-desktop";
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

fn payload(response: &QueryResponse) -> serde_json::Value {
    serde_json::from_str(&response.payload_json).expect("query payload JSON")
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
    let log_path = data_dir.join("service.log");
    let log_file = std::fs::File::create(&log_path).expect("create service log");
    let log_file_err = log_file.try_clone().expect("clone service log handle");

    let child = Command::new(env!("CARGO_BIN_EXE_endpoint-intelligence-service"))
        .arg("console")
        .env("EI_PIPE_NAME", &pipe_name)
        .env("EI_DATA_DIR", &data_dir)
        .env(
            "EI_DATABASE_PATH",
            data_dir.join("endpoint-intelligence.db"),
        )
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
            if *kind == query_kinds::TOPOLOGY {
                let topology = payload(&response);
                let processes = topology
                    .get("processes")
                    .and_then(serde_json::Value::as_array)
                    .expect("topology payload processes array");
                assert!(
                    !processes.is_empty(),
                    "topology must contain real processes on the CI machine"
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
}
