//! End-to-end named-pipe smoke test (Windows only): starts the real
//! service binary in console mode, connects exactly like the desktop
//! shell does (fresh OpenOptions pipe client), completes the handshake,
//! and runs a query. This path shipped broken twice (alpha localhost,
//! alpha.1 ERROR_PIPE_NOT_CONNECTED 233 on handshake read) because it
//! was never exercised end to end; CI on windows-latest now covers it.
#![cfg(windows)]

use ei_ipc_server::{
    decode_payload, message_kinds, query_kinds, read_frame, write_message, HandshakeRequest,
    HandshakeResponse, QueryRequest, QueryResponse, PROTOCOL_VERSION,
};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);

struct ServiceGuard(Child);
impl Drop for ServiceGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Same SQOS flags the desktop shell uses (SECURITY_SQOS_PRESENT |
/// SECURITY_IMPERSONATION) so server impersonation is exercised.
const PIPE_CLIENT_SQOS_FLAGS: u32 = 0x0010_0000 | 0x0002_0000;

fn connect(pipe_name: &str) -> std::io::Result<impl Read + Write> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(PIPE_CLIENT_SQOS_FLAGS)
        .open(pipe_name)
}

#[test]
fn console_service_handshake_and_query_over_named_pipe() {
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

    let child = Command::new(env!("CARGO_BIN_EXE_endpoint-intelligence-service"))
        .arg("console")
        .env("EI_PIPE_NAME", &pipe_name)
        .env("EI_DATA_DIR", &data_dir)
        .env(
            "EI_DATABASE_PATH",
            data_dir.join("endpoint-intelligence.db"),
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn service console");
    let mut service = ServiceGuard(child);

    // Wait for the pipe to accept a connection (service startup includes
    // runtime/collector initialization before the accept loop).
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    let mut pipe = loop {
        match connect(&pipe_name) {
            Ok(pipe) => break pipe,
            Err(err) => {
                if let Some(status) = service.0.try_wait().expect("poll service") {
                    panic!("service exited during startup with {status}; last pipe error: {err}");
                }
                assert!(
                    Instant::now() < deadline,
                    "pipe {pipe_name} never became connectable: {err}"
                );
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    };

    // Handshake, exactly like the desktop shell.
    write_message(
        &mut pipe,
        message_kinds::HANDSHAKE_REQUEST,
        &HandshakeRequest {
            client_name: "pipe-smoke-test".to_string(),
            protocol_version: PROTOCOL_VERSION,
        },
        MAX_FRAME_BYTES,
    )
    .expect("handshake write");
    let envelope = read_frame(&mut pipe, MAX_FRAME_BYTES)
        .expect("handshake read (ERROR_PIPE_NOT_CONNECTED regression)")
        .expect("service closed pipe during handshake");
    assert_eq!(envelope.kind, message_kinds::HANDSHAKE_RESPONSE);
    let response: HandshakeResponse = decode_payload(&envelope).expect("handshake decode");
    assert!(
        response.accepted,
        "handshake rejected: {}",
        response.message
    );

    // One real query over the same connection.
    write_message(
        &mut pipe,
        message_kinds::QUERY_REQUEST,
        &QueryRequest {
            request_id: "smoke-1".to_string(),
            kind: query_kinds::STATUS.to_string(),
            process_instance_id: String::new(),
            since_ms: 0,
            until_ms: 0,
            limit: 0,
            search: String::new(),
        },
        MAX_FRAME_BYTES,
    )
    .expect("query write");
    let envelope = read_frame(&mut pipe, MAX_FRAME_BYTES)
        .expect("query read")
        .expect("service closed pipe before query response");
    assert_eq!(envelope.kind, message_kinds::QUERY_RESPONSE);
    let response: QueryResponse = decode_payload(&envelope).expect("query decode");
    assert_eq!(response.request_id, "smoke-1");
    assert!(response.ok, "status query failed: {}", response.error);
}
