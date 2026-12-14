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
/// Hard cap on one subscribe replay batch (backpressure bound; mirrors
/// the frontend SUBSCRIBE_BATCH_LIMIT and the service replay page).
const SUBSCRIBE_MAX_EVENTS: usize = 500;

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
    //! Windows named-pipe client. One persistent, mutex-serialized
    //! connection is shared by every Tauri command. Alpha.2 opened a fresh
    //! connection for each of the UI's parallel refresh queries; each
    //! one-query client then closed immediately, which Windows reports to
    //! the server as ERROR_BROKEN_PIPE, and overlapping refreshes produced
    //! reconnect/auth bursts. The shared ei-ipc-server PipeClient handshakes
    //! once, serializes requests, and applies config-centralized reconnect
    //! backoff after transport failures without retrying a request.
    use super::{next_request_id, unavailable, AI_ASK_KIND, CLIENT_NAME};
    use ei_ipc_server::{
        message_kinds, ControlRequest, ControlResponse, PipeClient, PipeClientSettings,
        QueryRequest, QueryResponse,
    };
    use serde_json::{json, Value};
    use std::sync::Mutex;
    use std::time::Duration;

    static PIPE_CLIENT: Mutex<Option<PipeClient>> = Mutex::new(None);
    /// Dedicated subscribe connection: replay batches must never block
    /// or interleave with query/control frames on the shared client.
    static SUBSCRIBE_CLIENT: Mutex<Option<PipeClient>> = Mutex::new(None);

    fn settings(config: &ei_configuration::AppConfig) -> PipeClientSettings {
        PipeClientSettings {
            pipe_name: config.pipe_name.clone(),
            client_name: CLIENT_NAME.to_string(),
            max_frame_bytes: config.ipc_max_message_bytes,
            max_response_bytes: config.ipc_max_response_bytes,
            reconnect_initial_delay: Duration::from_millis(config.ipc_reconnect_initial_delay_ms),
            reconnect_max_delay: Duration::from_millis(config.ipc_reconnect_max_delay_ms),
        }
    }

    fn with_client<T>(
        config: &ei_configuration::AppConfig,
        operation: impl FnOnce(&mut PipeClient) -> T,
    ) -> T {
        let mut guard = PIPE_CLIENT.lock().unwrap_or_else(|p| p.into_inner());
        let desired = settings(config);
        if guard
            .as_ref()
            .map(|client| client.settings() != &desired)
            .unwrap_or(true)
        {
            *guard = Some(PipeClient::new(desired));
        }
        operation(guard.as_mut().expect("pipe client initialized"))
    }

    fn string_list(value: Option<&Value>) -> Vec<String> {
        value
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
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
            // graph_neighborhood params (graph-first plan §8).
            center_entity_id: params
                .get("center_entity_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            depth: params.get("depth").and_then(Value::as_u64).unwrap_or(0) as u32,
            relationship_kinds: string_list(params.get("relationship_kinds")),
            entity_kinds: string_list(params.get("entity_kinds")),
            at_ms: params.get("at_ms").and_then(Value::as_i64).unwrap_or(0),
        };
        let response: QueryResponse = match with_client(config, |client| {
            client.request(
                message_kinds::QUERY_REQUEST,
                &request,
                message_kinds::QUERY_RESPONSE,
            )
        }) {
            Ok(response) => response,
            Err(err) => return unavailable(format!("query failed: {err}")),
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

    pub fn subscribe_events(
        config: &ei_configuration::AppConfig,
        cursor: &str,
        limit: usize,
    ) -> Value {
        let max_events = limit.clamp(1, super::SUBSCRIBE_MAX_EVENTS);
        let mut guard = SUBSCRIBE_CLIENT.lock().unwrap_or_else(|p| p.into_inner());
        let desired = settings(config);
        if guard
            .as_ref()
            .map(|client| client.settings() != &desired)
            .unwrap_or(true)
        {
            *guard = Some(PipeClient::new(desired));
        }
        let client = guard.as_mut().expect("subscribe client initialized");
        match client.subscribe_replay(&next_request_id(), cursor, max_events) {
            Ok((notifications, more)) => {
                let mut events = Vec::new();
                let mut next_cursor = cursor.to_string();
                for notification in notifications {
                    if let Ok(event) = serde_json::from_str::<Value>(&notification.event_json) {
                        if let Some(id) = event.get("event_id").and_then(Value::as_str) {
                            next_cursor = id.to_string();
                        }
                        events.push(event);
                    }
                }
                json!({
                    "ok": true,
                    "data": { "events": events, "cursor": next_cursor, "more": more },
                })
            }
            Err(err) => unavailable(format!("subscribe failed: {err}")),
        }
    }

    pub fn control(
        config: &ei_configuration::AppConfig,
        action: &str,
        params: &Value,
        approval: bool,
    ) -> Value {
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
        let response: ControlResponse = match with_client(config, |client| {
            client.request(
                message_kinds::CONTROL_REQUEST,
                &request,
                message_kinds::CONTROL_RESPONSE,
            )
        }) {
            Ok(response) => response,
            Err(err) => return unavailable(format!("control failed: {err}")),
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

    pub fn subscribe_events(
        _config: &ei_configuration::AppConfig,
        _cursor: &str,
        _limit: usize,
    ) -> Value {
        unavailable(
            "the Endpoint Intelligence service runs on Windows; event subscription is unavailable in this build",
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

/// One bounded IPC Subscribe cursor-replay batch (graph-first plan
/// §11): `cursor` is the last event id the UI saw; the reply carries
/// the next cursor and whether more replay remains.
#[tauri::command]
fn subscribe_events(cursor: String, limit: usize) -> Value {
    match load_config() {
        Ok(config) => pipe_client::subscribe_events(&config, &cursor, limit),
        Err(value) => value,
    }
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_status,
            query,
            control,
            subscribe_events
        ])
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
