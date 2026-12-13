//! Secure IPC contract between the desktop app and the Windows Service
//! (plan §13.1, §13.4): Protocol Buffers messages over named pipes,
//! length-prefixed framing, protocol versioning, per-operation
//! authorization and rate limiting.
//!
//! The pipe listener itself lives in the windows-service crate (Windows
//! ACLs/authentication are platform APIs); this crate is transport-agnostic
//! so the contract, framing and authorization are testable on any OS.
//! Message definitions mirror `contracts/protobuf/endpoint_intelligence.proto`
//! — keep both in sync; field tags must never be reused.

use prost::Message;
use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use thiserror::Error;

/// IPC protocol version. Handshakes with a different version are rejected
/// with an explicit message, never silently mis-parsed (§13.4).
pub const PROTOCOL_VERSION: u32 = 1;
/// Server name reported in handshakes.
pub const SERVER_NAME: &str = "endpoint-intelligence-service";
/// Frame header size: u32 big-endian payload length.
pub const FRAME_HEADER_BYTES: usize = 4;
/// Default frame cap, mirroring ei-configuration's default (4 MiB). The
/// service passes the configured `ipc_max_message_bytes` explicitly.
pub const DEFAULT_MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
/// Rate-limit window for [`RateLimiter`].
pub const RATE_LIMIT_WINDOW_MS: i64 = 1_000;

// ---------------------------------------------------------------------------
// Protobuf messages (prost derive; no protoc needed at build time).
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq, Message)]
pub struct HandshakeRequest {
    #[prost(string, tag = "1")]
    pub client_name: String,
    #[prost(uint32, tag = "2")]
    pub protocol_version: u32,
}

#[derive(Clone, PartialEq, Message)]
pub struct HandshakeResponse {
    #[prost(string, tag = "1")]
    pub server_name: String,
    #[prost(uint32, tag = "2")]
    pub protocol_version: u32,
    #[prost(bool, tag = "3")]
    pub accepted: bool,
    #[prost(string, tag = "4")]
    pub message: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct QueryRequest {
    #[prost(string, tag = "1")]
    pub request_id: String,
    /// One of [`query_kinds`]; payload shapes in
    /// contracts/json-schema/query-payloads.md.
    #[prost(string, tag = "2")]
    pub kind: String,
    #[prost(string, tag = "3")]
    pub process_instance_id: String,
    #[prost(int64, tag = "4")]
    pub since_ms: i64,
    #[prost(int64, tag = "5")]
    pub until_ms: i64,
    #[prost(uint32, tag = "6")]
    pub limit: u32,
    #[prost(string, tag = "7")]
    pub search: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct QueryResponse {
    #[prost(string, tag = "1")]
    pub request_id: String,
    #[prost(bool, tag = "2")]
    pub ok: bool,
    #[prost(string, tag = "3")]
    pub error: String,
    /// JSON document whose shape depends on the query kind.
    #[prost(string, tag = "4")]
    pub payload_json: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct SubscribeRequest {
    #[prost(string, tag = "1")]
    pub request_id: String,
    /// Replay cursor: last event_id the client saw ("" = live only).
    /// Supports reconnect + cursor replay (plan §7.3).
    #[prost(string, tag = "2")]
    pub cursor_event_id: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct EventNotification {
    /// Serialized ei-common EventEnvelope JSON.
    #[prost(string, tag = "1")]
    pub event_json: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct HealthRequest {}

#[derive(Clone, PartialEq, Message)]
pub struct HealthResponse {
    /// "ok" | "degraded" | "error" (see ei-common collector_status).
    #[prost(string, tag = "1")]
    pub status: String,
    /// JSON array of ei-common CollectorHealth.
    #[prost(string, tag = "2")]
    pub collectors_json: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ControlRequest {
    #[prost(string, tag = "1")]
    pub request_id: String,
    /// Control action name (see contracts/json-schema/query-payloads.md).
    #[prost(string, tag = "2")]
    pub action: String,
    #[prost(string, tag = "3")]
    pub params_json: String,
    /// Single-use approval token from the approval workflow (plan §12.2).
    /// Empty is never valid for a destructive action.
    #[prost(string, tag = "4")]
    pub approval_token: String,
}

#[derive(Clone, PartialEq, Message)]
pub struct ControlResponse {
    #[prost(string, tag = "1")]
    pub request_id: String,
    #[prost(bool, tag = "2")]
    pub ok: bool,
    #[prost(string, tag = "3")]
    pub error: String,
    #[prost(string, tag = "4")]
    pub result_json: String,
}

/// Transport envelope: message kind + protobuf-encoded payload. A string
/// kind (instead of a proto oneof) lets newer clients be rejected by name
/// with a clear error rather than an unknown-field decode.
#[derive(Clone, PartialEq, Message)]
pub struct Envelope {
    #[prost(string, tag = "1")]
    pub kind: String,
    #[prost(bytes = "vec", tag = "2")]
    pub payload: Vec<u8>,
}

/// Envelope kind strings.
pub mod message_kinds {
    pub const HANDSHAKE_REQUEST: &str = "handshake_request";
    pub const HANDSHAKE_RESPONSE: &str = "handshake_response";
    pub const QUERY_REQUEST: &str = "query_request";
    pub const QUERY_RESPONSE: &str = "query_response";
    pub const SUBSCRIBE_REQUEST: &str = "subscribe_request";
    pub const EVENT_NOTIFICATION: &str = "event_notification";
    pub const HEALTH_REQUEST: &str = "health_request";
    pub const HEALTH_RESPONSE: &str = "health_response";
    pub const CONTROL_REQUEST: &str = "control_request";
    pub const CONTROL_RESPONSE: &str = "control_response";
}

/// Query kinds accepted in [`QueryRequest::kind`]. Payload JSON shapes are
/// specified in contracts/json-schema/query-payloads.md.
pub mod query_kinds {
    pub const STATUS: &str = "status";
    pub const TOPOLOGY: &str = "topology";
    pub const PROCESS_DETAILS: &str = "process_details";
    pub const TIMELINE: &str = "timeline";
    pub const CONNECTIONS: &str = "connections";
    pub const FILES: &str = "files";
    pub const REGISTRY: &str = "registry";
    pub const SERVICES: &str = "services";
    pub const RESOURCES: &str = "resources";
    pub const DETECTIONS: &str = "detections";
    pub const INVESTIGATIONS: &str = "investigations";
    pub const AI_STATUS: &str = "ai_status";
    pub const POLICIES: &str = "policies";
    pub const SEARCH: &str = "search";
}

pub const QUERY_KINDS: &[&str] = &[
    query_kinds::STATUS,
    query_kinds::TOPOLOGY,
    query_kinds::PROCESS_DETAILS,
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
    query_kinds::SEARCH,
];

pub fn is_valid_query_kind(kind: &str) -> bool {
    QUERY_KINDS.contains(&kind)
}

// ---------------------------------------------------------------------------
// Framing: u32 BE length + prost Envelope.
// ---------------------------------------------------------------------------

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("protobuf decode error: {0}")]
    Decode(#[from] prost::DecodeError),
    #[error("frame of {size} bytes exceeds maximum {max} bytes")]
    FrameTooLarge { size: usize, max: usize },
    #[error("truncated frame: expected {expected} bytes, got {actual}")]
    Truncated { expected: usize, actual: usize },
}

pub type Result<T> = std::result::Result<T, IpcError>;

/// Encodes one framed message ready for the pipe.
pub fn encode_frame(envelope: &Envelope, max_bytes: usize) -> Result<Vec<u8>> {
    let payload = envelope.encode_to_vec();
    if payload.len() > max_bytes {
        return Err(IpcError::FrameTooLarge {
            size: payload.len(),
            max: max_bytes,
        });
    }
    let mut out = Vec::with_capacity(FRAME_HEADER_BYTES + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Encodes a typed message into a framed envelope.
pub fn encode_message<T: Message>(kind: &str, message: &T, max_bytes: usize) -> Result<Vec<u8>> {
    encode_frame(
        &Envelope {
            kind: kind.to_string(),
            payload: message.encode_to_vec(),
        },
        max_bytes,
    )
}

pub fn write_frame<W: Write>(writer: &mut W, envelope: &Envelope, max_bytes: usize) -> Result<()> {
    let frame = encode_frame(envelope, max_bytes)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

pub fn write_message<W: Write, T: Message>(
    writer: &mut W,
    kind: &str,
    message: &T,
    max_bytes: usize,
) -> Result<()> {
    let frame = encode_message(kind, message, max_bytes)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

/// Reads one frame. `Ok(None)` means a clean EOF at a frame boundary
/// (client disconnected between messages); a partial frame is an error,
/// never a silently dropped message.
pub fn read_frame<R: Read>(reader: &mut R, max_bytes: usize) -> Result<Option<Envelope>> {
    let mut header = [0u8; FRAME_HEADER_BYTES];
    match read_up_to(reader, &mut header)? {
        0 => return Ok(None),
        n if n < FRAME_HEADER_BYTES => {
            return Err(IpcError::Truncated {
                expected: FRAME_HEADER_BYTES,
                actual: n,
            })
        }
        _ => {}
    }
    let size = u32::from_be_bytes(header) as usize;
    if size > max_bytes {
        return Err(IpcError::FrameTooLarge {
            size,
            max: max_bytes,
        });
    }
    let mut payload = vec![0u8; size];
    let read = read_up_to(reader, &mut payload)?;
    if read < size {
        return Err(IpcError::Truncated {
            expected: size,
            actual: read,
        });
    }
    Ok(Some(Envelope::decode(payload.as_slice())?))
}

/// Decodes the payload of an envelope as a typed message.
pub fn decode_payload<T: Message + Default>(envelope: &Envelope) -> Result<T> {
    Ok(T::decode(envelope.payload.as_slice())?)
}

fn read_up_to<R: Read>(reader: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// Validates a handshake against the current protocol version.
pub fn validate_handshake(request: &HandshakeRequest) -> HandshakeResponse {
    let accepted = request.protocol_version == PROTOCOL_VERSION;
    HandshakeResponse {
        server_name: SERVER_NAME.to_string(),
        protocol_version: PROTOCOL_VERSION,
        accepted,
        message: if accepted {
            "ok".to_string()
        } else {
            format!(
                "unsupported protocol version {} (server speaks {PROTOCOL_VERSION})",
                request.protocol_version
            )
        },
    }
}

// ---------------------------------------------------------------------------
// Authorization (plan §13.4: authorization per operation; §12 control rules).
// ---------------------------------------------------------------------------

/// Client role, derived by the service from the authenticated pipe client
/// (Windows token/groups), never trusted from the request payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Reader,
    Operator,
    Admin,
}

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        match s.trim().to_ascii_lowercase().as_str() {
            "reader" => Some(Role::Reader),
            "operator" => Some(Role::Operator),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Role::Reader => "reader",
            Role::Operator => "operator",
            Role::Admin => "admin",
        }
    }
}

/// Operation names checked by [`authorize`].
pub mod operations {
    pub const HANDSHAKE: &str = "handshake";
    pub const QUERY: &str = "query";
    pub const SUBSCRIBE: &str = "subscribe";
    pub const HEALTH: &str = "health";
    pub const POLICY_WRITE: &str = "policy_write";
    pub const POLICY_DELETE: &str = "policy_delete";
    pub const CONTROL: &str = "control";
    pub const CONTROL_DESTRUCTIVE: &str = "control_destructive";
    pub const DESTRUCTIVE: &str = "destructive";
}

/// Destructive operations always require Admin (plan §12.2, §25).
pub fn is_destructive_operation(operation: &str) -> bool {
    matches!(
        operation,
        operations::CONTROL_DESTRUCTIVE | operations::DESTRUCTIVE | operations::POLICY_DELETE
    )
}

/// Per-operation authorization:
/// - handshake/query/subscribe/health: Reader and above;
/// - policy writes: Operator and above;
/// - control actions and anything destructive: Admin only;
/// - unknown operations: denied (fail closed).
pub fn authorize(role: Role, operation: &str) -> bool {
    match operation {
        operations::HANDSHAKE | operations::QUERY | operations::SUBSCRIBE | operations::HEALTH => {
            role >= Role::Reader
        }
        operations::POLICY_WRITE => role >= Role::Operator,
        operations::CONTROL => role >= Role::Admin,
        op if is_destructive_operation(op) => role >= Role::Admin,
        _ => false,
    }
}

/// Maps an envelope kind to the operation it requires, for dispatch checks.
/// Response/notification kinds are server-to-client and return `None`.
pub fn operation_for_kind(kind: &str) -> Option<&'static str> {
    match kind {
        message_kinds::HANDSHAKE_REQUEST => Some(operations::HANDSHAKE),
        message_kinds::QUERY_REQUEST => Some(operations::QUERY),
        message_kinds::SUBSCRIBE_REQUEST => Some(operations::SUBSCRIBE),
        message_kinds::HEALTH_REQUEST => Some(operations::HEALTH),
        message_kinds::CONTROL_REQUEST => Some(operations::CONTROL),
        _ => None,
    }
}

/// Fixed-window per-client rate limiter (§13.4). `limit_per_sec` comes from
/// configuration (`ipc_rate_limit_per_sec`).
#[derive(Debug, Clone)]
pub struct RateLimiter {
    limit_per_sec: u32,
    window_start_ms: i64,
    count_in_window: u32,
}

impl RateLimiter {
    pub fn new(limit_per_sec: u32) -> Self {
        Self {
            limit_per_sec: limit_per_sec.max(1),
            window_start_ms: 0,
            count_in_window: 0,
        }
    }

    pub fn allow(&mut self, now_ms: i64) -> bool {
        if now_ms - self.window_start_ms >= RATE_LIMIT_WINDOW_MS || now_ms < self.window_start_ms {
            self.window_start_ms = now_ms;
            self.count_in_window = 0;
        }
        if self.count_in_window >= self.limit_per_sec {
            return false;
        }
        self.count_in_window += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frame_round_trip_and_clean_eof() {
        let request = QueryRequest {
            request_id: "r1".into(),
            kind: query_kinds::TOPOLOGY.into(),
            process_instance_id: String::new(),
            since_ms: 100,
            until_ms: 200,
            limit: 50,
            search: String::new(),
        };
        let mut wire = Vec::new();
        write_message(
            &mut wire,
            message_kinds::QUERY_REQUEST,
            &request,
            DEFAULT_MAX_FRAME_BYTES,
        )
        .unwrap();
        let mut cursor = Cursor::new(wire);
        let envelope = read_frame(&mut cursor, DEFAULT_MAX_FRAME_BYTES)
            .unwrap()
            .unwrap();
        assert_eq!(envelope.kind, message_kinds::QUERY_REQUEST);
        let decoded: QueryRequest = decode_payload(&envelope).unwrap();
        assert_eq!(decoded, request);
        // Clean EOF at frame boundary.
        assert!(read_frame(&mut cursor, DEFAULT_MAX_FRAME_BYTES)
            .unwrap()
            .is_none());
    }

    #[test]
    fn oversized_and_truncated_frames_are_errors() {
        let big = Envelope {
            kind: "x".into(),
            payload: vec![0u8; 2048],
        };
        assert!(matches!(
            encode_frame(&big, 1024),
            Err(IpcError::FrameTooLarge { .. })
        ));
        let frame = encode_frame(&big, DEFAULT_MAX_FRAME_BYTES).unwrap();
        let mut cursor = Cursor::new(frame[..10].to_vec());
        assert!(matches!(
            read_frame(&mut cursor, DEFAULT_MAX_FRAME_BYTES),
            Err(IpcError::Truncated { .. })
        ));
        // Declared length beyond the cap is rejected before allocating.
        let mut header = Vec::new();
        header.extend_from_slice(&u32::MAX.to_be_bytes());
        let mut cursor = Cursor::new(header);
        assert!(matches!(
            read_frame(&mut cursor, DEFAULT_MAX_FRAME_BYTES),
            Err(IpcError::FrameTooLarge { .. })
        ));
    }

    #[test]
    fn handshake_version_gate() {
        let ok = validate_handshake(&HandshakeRequest {
            client_name: "desktop".into(),
            protocol_version: PROTOCOL_VERSION,
        });
        assert!(ok.accepted);
        let bad = validate_handshake(&HandshakeRequest {
            client_name: "desktop".into(),
            protocol_version: PROTOCOL_VERSION + 1,
        });
        assert!(!bad.accepted);
        assert!(bad.message.contains("unsupported"));
    }

    #[test]
    fn authorization_matrix_fails_closed() {
        assert!(authorize(Role::Reader, operations::QUERY));
        assert!(authorize(Role::Reader, operations::SUBSCRIBE));
        assert!(authorize(Role::Reader, operations::HEALTH));
        assert!(!authorize(Role::Reader, operations::POLICY_WRITE));
        assert!(authorize(Role::Operator, operations::POLICY_WRITE));
        assert!(!authorize(Role::Operator, operations::CONTROL));
        assert!(!authorize(Role::Operator, operations::CONTROL_DESTRUCTIVE));
        assert!(!authorize(Role::Operator, operations::POLICY_DELETE));
        assert!(authorize(Role::Admin, operations::CONTROL));
        assert!(authorize(Role::Admin, operations::CONTROL_DESTRUCTIVE));
        assert!(!authorize(Role::Admin, "launch_missiles"));
        assert_eq!(
            operation_for_kind(message_kinds::CONTROL_REQUEST),
            Some(operations::CONTROL)
        );
        assert_eq!(operation_for_kind(message_kinds::QUERY_RESPONSE), None);
    }

    #[test]
    fn rate_limiter_windows() {
        let mut limiter = RateLimiter::new(2);
        assert!(limiter.allow(1_000));
        assert!(limiter.allow(1_100));
        assert!(!limiter.allow(1_200));
        assert!(limiter.allow(2_000)); // next window
    }

    #[test]
    fn query_kinds_are_the_documented_set() {
        assert_eq!(QUERY_KINDS.len(), 14);
        for kind in QUERY_KINDS {
            assert!(is_valid_query_kind(kind));
        }
        assert!(!is_valid_query_kind("everything"));
    }
}
