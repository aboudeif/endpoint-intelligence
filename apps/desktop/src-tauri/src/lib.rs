//! Endpoint Intelligence desktop shell.
//!
//! The frontend never talks to privileged Windows APIs directly (plan §3/§4):
//! it invokes the `query` / `control` / `get_status` Tauri commands here, and
//! this shell speaks the ei-ipc-server contract (length-prefixed protobuf
//! envelopes) to the Windows Service over its named pipe. The pipe name and
//! frame cap come from ei-configuration (`EI_PIPE_NAME` etc. override the
//! defaults, e.g. `\\.\pipe\endpoint-intelligence`).
//!
//! Failure is always structured: on non-Windows builds, or when the pipe
//! cannot be reached / the handshake is rejected, commands return
//! `{ "ok": false, "error": "service_unavailable", "message": ... }` so the
//! UI shows an explicit connection state instead of placeholder data.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

/// Error code the UI keys its connection-state banner on.
const SERVICE_UNAVAILABLE: &str = "service_unavailable";
/// Client name sent in the IPC handshake.
const CLIENT_NAME: &str = "endpoint-intelligence-desktop";
/// Query kind the UI uses for AI questions; not part of the service query
/// contract, so it is forwarded as a control action of the same name and the
/// service may honestly refuse it.
const AI_ASK_KIND: &str = "ai_ask";

static REQUEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_request_id() -> String {
    let seq = REQUEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("desktop-{nanos}-{seq}")
}

fn unavailable(message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "error": SERVICE_UNAVAILABLE,
        "message": message.into(),
    })
}

/// Loads configuration (defaults + `EI_*` env overrides). A config error is
/// reported as unavailable rather than crashing the shell.
fn load_config() -> Result<ei_configuration::AppConfig, Value> {
    ei_configuration::AppConfig::load(None)
        .map_err(|err| unavailable(format!("invalid configuration: {err}")))
}

#[cfg(windows)]
mod pipe_client {
    //! Windows named-pipe client. A fresh connection per command keeps the
    //! shell stateless; the UI poll rate is far below the service rate limit.
    use super::{next_request_id, unavailable, AI_ASK_KIND, CLIENT_NAME};
    use ei_ipc_server::{
        decode_payload, message_kinds, read_frame, write_message, ControlRequest, ControlResponse,
        HandshakeRequest, HandshakeResponse, QueryRequest, QueryResponse, PROTOCOL_VERSION,
    };
    use serde_json::{json, Value};
    use std::fs::OpenOptions;
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;

    /// CreateFile flags for named-pipe clients: SECURITY_SQOS_PRESENT |
    /// SECURITY_IMPERSONATION, so the service may impersonate this client
    /// to map its token to a role (plan §13.4). Without these the server
    /// only gets an anonymous token.
    const PIPE_CLIENT_SQOS_FLAGS: u32 = 0x0010_0000 | 0x0002_0000;

    /// Opens the pipe and performs the protocol handshake.
    fn connect(config: &ei_configuration::AppConfig) -> Result<impl Read + Write, Value> {
        let mut pipe = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(PIPE_CLIENT_SQOS_FLAGS)
            .open(&config.pipe_name)
            .map_err(|err| {
                unavailable(format!(
                    "cannot open service pipe {}: {err}",
                    config.pipe_name
                ))
            })?;

        let handshake = HandshakeRequest {
            client_name: CLIENT_NAME.to_string(),
            protocol_version: PROTOCOL_VERSION,
        };
        write_message(
            &mut pipe,
            message_kinds::HANDSHAKE_REQUEST,
            &handshake,
            config.ipc_max_message_bytes,
        )
        .map_err(|err| unavailable(format!("handshake write failed: {err}")))?;

        let envelope = read_frame(&mut pipe, config.ipc_max_message_bytes)
            .map_err(|err| unavailable(format!("handshake read failed: {err}")))?
            .ok_or_else(|| unavailable("service closed the pipe during handshake"))?;
        if envelope.kind != message_kinds::HANDSHAKE_RESPONSE {
            return Err(unavailable(format!(
                "unexpected handshake response kind: {}",
                envelope.kind
            )));
        }
        let response: HandshakeResponse = decode_payload(&envelope)
            .map_err(|err| unavailable(format!("handshake decode failed: {err}")))?;
        if !response.accepted {
            return Err(unavailable(format!(
                "service rejected handshake: {}",
                response.message
            )));
        }
        Ok(pipe)
    }

    pub fn query(config: &ei_configuration::AppConfig, kind: &str, params: &Value) -> Value {
        if kind == AI_ASK_KIND {
            // Forward as a control action; wrap the result as a query payload.
            let result = control(config, AI_ASK_KIND, params, false);
            if result.get("ok").and_then(Value::as_bool) == Some(true) {
                return json!({ "ok": true, "data": result });
            }
            return result;
        }
        if !ei_ipc_server::is_valid_query_kind(kind) {
            return json!({
                "ok": false,
                "error": "unknown_query_kind",
                "message": format!("unknown query kind: {kind}"),
            });
        }

        let mut pipe = match connect(config) {
            Ok(pipe) => pipe,
            Err(value) => return value,
        };
        let request = QueryRequest {
            request_id: next_request_id(),
            kind: kind.to_string(),
            process_instance_id: params
                .get("instance_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            since_ms: params.get("since_ms").and_then(Value::as_i64).unwrap_or(0),
            until_ms: params.get("until_ms").and_then(Value::as_i64).unwrap_or(0),
            limit: params.get("limit").and_then(Value::as_u64).unwrap_or(0) as u32,
            search: params
                .get("text")
                .or_else(|| params.get("search"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        };
        if let Err(err) = write_message(
            &mut pipe,
            message_kinds::QUERY_REQUEST,
            &request,
            config.ipc_max_message_bytes,
        ) {
            return unavailable(format!("query write failed: {err}"));
        }
        let envelope = match read_frame(&mut pipe, config.ipc_max_message_bytes) {
            Ok(Some(envelope)) => envelope,
            Ok(None) => return unavailable("service closed the pipe before answering"),
            Err(err) => return unavailable(format!("query read failed: {err}")),
        };
        if envelope.kind != message_kinds::QUERY_RESPONSE {
            return unavailable(format!("unexpected response kind: {}", envelope.kind));
        }
        let response: QueryResponse = match decode_payload(&envelope) {
            Ok(response) => response,
            Err(err) => return unavailable(format!("query decode failed: {err}")),
        };
        if !response.ok {
            return json!({
                "ok": false,
                "error": if response.error.is_empty() { "query_failed".to_string() } else { response.error },
                "message": "service returned an error for this query",
            });
        }
        match serde_json::from_str::<Value>(&response.payload_json) {
            Ok(data) => json!({ "ok": true, "data": data }),
            Err(err) => unavailable(format!("service payload is not valid JSON: {err}")),
        }
    }

    pub fn control(
        config: &ei_configuration::AppConfig,
        action: &str,
        params: &Value,
        approval: bool,
    ) -> Value {
        let mut pipe = match connect(config) {
            Ok(pipe) => pipe,
            Err(value) => return value,
        };
        let request = ControlRequest {
            request_id: next_request_id(),
            action: action.to_string(),
            params_json: params.to_string(),
            // The UI only sets `approval` after its explicit confirm dialog
            // (plan §25). The service remains the authority: it validates
            // the token/role and audits every control action.
            approval_token: if approval {
                "approved-in-desktop-ui".to_string()
            } else {
                String::new()
            },
        };
        if let Err(err) = write_message(
            &mut pipe,
            message_kinds::CONTROL_REQUEST,
            &request,
            config.ipc_max_message_bytes,
        ) {
            return unavailable(format!("control write failed: {err}"));
        }
        let envelope = match read_frame(&mut pipe, config.ipc_max_message_bytes) {
            Ok(Some(envelope)) => envelope,
            Ok(None) => return unavailable("service closed the pipe before answering"),
            Err(err) => return unavailable(format!("control read failed: {err}")),
        };
        if envelope.kind != message_kinds::CONTROL_RESPONSE {
            return unavailable(format!("unexpected response kind: {}", envelope.kind));
        }
        let response: ControlResponse = match decode_payload(&envelope) {
            Ok(response) => response,
            Err(err) => return unavailable(format!("control decode failed: {err}")),
        };
        if !response.ok {
            return json!({
                "ok": false,
                "error": if response.error.is_empty() { "control_failed".to_string() } else { response.error.clone() },
                "message": if response.error.is_empty() { "service refused the control action".to_string() } else { response.error },
            });
        }
        let mut result =
            serde_json::from_str::<Value>(&response.result_json).unwrap_or_else(|_| json!({}));
        if let Some(object) = result.as_object_mut() {
            object.insert("ok".to_string(), Value::Bool(true));
        } else {
            result = json!({ "ok": true, "result": result });
        }
        result
    }
}

#[cfg(not(windows))]
mod pipe_client {
    use super::unavailable;
    use serde_json::Value;

    pub fn query(_config: &ei_configuration::AppConfig, _kind: &str, _params: &Value) -> Value {
        unavailable(
            "the Endpoint Intelligence service runs on Windows; this build cannot reach its named pipe",
        )
    }

    pub fn control(
        _config: &ei_configuration::AppConfig,
        _action: &str,
        _params: &Value,
        _approval: bool,
    ) -> Value {
        unavailable(
            "the Endpoint Intelligence service runs on Windows; control actions are unavailable in this build",
        )
    }
}

/// Generic service query. `kind` is one of the ei-ipc-server query kinds
/// (status, topology, process_details, timeline, connections, files,
/// registry, services, resources, detections, investigations, ai_status,
/// policies, search) plus `ai_ask`, forwarded as a control action.
#[tauri::command]
fn query(kind: String, params: Value) -> Value {
    match load_config() {
        Ok(config) => pipe_client::query(&config, &kind, &params),
        Err(value) => value,
    }
}

/// Service status (typed wrapper over the `status` query).
#[tauri::command]
fn get_status() -> Value {
    query(
        ei_ipc_server::query_kinds::STATUS.to_string(),
        Value::Object(Default::default()),
    )
}

/// Control action (terminate, block, policy apply, profile change, ...).
/// `approval` must only be true after the UI's explicit confirm dialog.
#[tauri::command]
fn control(action: String, params: Value, approval: bool) -> Value {
    match load_config() {
        Ok(config) => pipe_client::control(&config, &action, &params, approval),
        Err(value) => value,
    }
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![get_status, query, control])
        .run(tauri::generate_context!())
        .expect("error while running Endpoint Intelligence desktop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_shape_is_structured() {
        let value = unavailable("pipe missing");
        assert_eq!(value["ok"], Value::Bool(false));
        assert_eq!(
            value["error"],
            Value::String(SERVICE_UNAVAILABLE.to_string())
        );
        assert_eq!(value["message"], Value::String("pipe missing".to_string()));
    }

    #[test]
    fn request_ids_are_unique() {
        assert_ne!(next_request_id(), next_request_id());
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_query_is_unavailable_not_fake() {
        let value = query("status".to_string(), json!({}));
        assert_eq!(value["ok"], Value::Bool(false));
        assert_eq!(
            value["error"],
            Value::String(SERVICE_UNAVAILABLE.to_string())
        );
    }
}
