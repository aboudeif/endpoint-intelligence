//! Windows Service host (plan §13): SCM lifecycle, least-privilege service
//! identity, ACL-restricted named-pipe IPC with per-client authentication
//! (token → role), framing/size/rate limits from configuration.
//!
//! Console mode runs the same runtime + pipe server for development.
//! On non-Windows, console mode runs the agent with IPC honestly disabled
//! (logged, health-visible) and service subcommands return `Unavailable`.

use ei_agent_runtime::AgentRuntime;
use ei_configuration::AppConfig;
use ei_ipc_server::{
    authorize, decode_payload, message_kinds, operation_for_kind, read_frame, validate_handshake,
    write_message_chunked, ControlRequest, HandshakeRequest, HealthRequest, HealthResponse,
    QueryRequest, RateLimiter, Role, SubscribeRequest,
};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// SCM service name / display name (data, defined once).
pub const SERVICE_NAME: &str = "EndpointIntelligence";
pub const SERVICE_DISPLAY_NAME: &str = "Endpoint Intelligence";
pub const SERVICE_DESCRIPTION: &str =
    "Endpoint Intelligence monitoring service (observation by default; control only when enabled and approved).";
/// Maximum simultaneous pipe clients; the desktop app uses one, the rest is
/// headroom for tooling. Bounded so clients cannot exhaust threads.
pub const MAX_PIPE_CLIENTS: u32 = 8;
/// Pipe buffer size; frames larger than this are still handled by the
/// framing layer up to the configured message cap.
pub const PIPE_BUFFER_BYTES: u32 = 64 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Console,
    Service,
    Install,
    Uninstall,
    Start,
    Stop,
    Status,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cli {
    pub command: Command,
    pub config_path: Option<PathBuf>,
    /// Explicit confirmation for privileged operations (plan §25).
    pub yes: bool,
}

pub fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut command = Command::Console;
    let mut config_path = None;
    let mut yes = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "console" => command = Command::Console,
            "service" => command = Command::Service,
            "install" => command = Command::Install,
            "uninstall" => command = Command::Uninstall,
            "start" => command = Command::Start,
            "stop" => command = Command::Stop,
            "status" => command = Command::Status,
            "--yes" => yes = true,
            "--config" => {
                let value = iter.next().ok_or("--config requires a path".to_string())?;
                config_path = Some(PathBuf::from(value));
            }
            other if other.starts_with("--config=") => {
                config_path = Some(PathBuf::from(&other["--config=".len()..]));
            }
            "--help" | "-h" => {
                return Err(usage());
            }
            other => return Err(format!("unknown argument {other:?}\n{}", usage())),
        }
    }
    Ok(Cli {
        command,
        config_path,
        yes,
    })
}

pub fn usage() -> String {
    format!(
        "Usage: {SERVICE_NAME} <console|service|install|uninstall|start|stop|status> [--config PATH] [--yes]\n\
         console    run agent + IPC pipe in the foreground (development)\n\
         service    run under the Windows Service Control Manager\n\
         install    register the service (privileged; requires --yes)\n\
         uninstall  stop and remove the service (privileged; requires --yes)\n\
         start|stop control the installed service (privileged; requires --yes)\n\
         status     print service status"
    )
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error("{0}")]
    Message(String),
    #[error("unavailable on this platform: {0}")]
    Unavailable(String),
    #[error("privileged operation requires explicit --yes confirmation")]
    ConfirmationRequired,
}

pub type ServiceResult<T> = Result<T, ServiceError>;

fn require_yes(cli: &Cli) -> ServiceResult<()> {
    if cli.yes {
        Ok(())
    } else {
        Err(ServiceError::ConfirmationRequired)
    }
}

pub fn load_config(cli: &Cli) -> ServiceResult<AppConfig> {
    AppConfig::load(cli.config_path.as_deref())
        .map_err(|e| ServiceError::Message(format!("loading configuration: {e}")))
}

/// Entry point shared by the service binary and the installer CLI.
pub fn run(cli: Cli) -> ServiceResult<()> {
    match cli.command {
        Command::Console => run_console(&cli),
        Command::Service => run_service_mode(&cli),
        Command::Install => {
            require_yes(&cli)?;
            let config = load_config(&cli)?;
            platform::install(&config)
        }
        Command::Uninstall => {
            require_yes(&cli)?;
            platform::uninstall()
        }
        Command::Start => {
            require_yes(&cli)?;
            platform::start()
        }
        Command::Stop => {
            require_yes(&cli)?;
            platform::stop()
        }
        Command::Status => {
            let status = platform::status()?;
            println!("{SERVICE_NAME}: {status}");
            Ok(())
        }
    }
}

fn run_console(cli: &Cli) -> ServiceResult<()> {
    let config = load_config(cli)?;
    let runtime =
        AgentRuntime::new(config.clone()).map_err(|e| ServiceError::Message(e.to_string()))?;
    let runtime = Arc::new(Mutex::new(runtime));
    let stop = Arc::new(AtomicBool::new(false));
    install_ctrlc_handler(stop.clone());
    platform::serve(runtime, &config, stop)
}

fn run_service_mode(cli: &Cli) -> ServiceResult<()> {
    #[cfg(windows)]
    {
        windows_impl::run_service_mode(cli)
    }
    #[cfg(not(windows))]
    {
        let _ = cli;
        Err(ServiceError::Unavailable(
            "Windows Service mode requires Windows".into(),
        ))
    }
}

fn install_ctrlc_handler(stop: Arc<AtomicBool>) {
    // No signal crate in the workspace; console mode relies on the host
    // terminating the process, and the runtime drains on loop exit when
    // the flag is set by the service control handler. Documented honestly
    // rather than pretending Ctrl-C is graceful everywhere.
    let _ = stop;
}

/// Shared per-connection IPC dispatch: handshake first, then authorized,
/// rate-limited query/health/subscribe/control frames. Transport-agnostic
/// (any Read+Write), so it is unit-tested over in-memory pipes.
///
/// `authenticate` is invoked only AFTER the first frame has been read:
/// Windows refuses ImpersonateNamedPipeClient before the server has read
/// data from the pipe (0x80070558, "Unable to impersonate using a named
/// pipe until data has been read from that pipe") — authenticating in the
/// accept loop disconnected every client in alpha.1.
pub fn serve_connection<S: Read + Write>(
    stream: &mut S,
    runtime: &Arc<Mutex<AgentRuntime>>,
    authenticate: impl FnOnce() -> (Role, String),
    max_frame_bytes: usize,
    max_response_bytes: usize,
    rate_limit_per_sec: u32,
) {
    let mut limiter = RateLimiter::new(rate_limit_per_sec);
    let mut handshaken = false;
    let mut authenticate = Some(authenticate);
    let mut role = Role::Reader;
    let mut actor = String::from("unauthenticated");
    loop {
        let envelope = match read_frame(stream, max_frame_bytes) {
            Ok(Some(envelope)) => envelope,
            Ok(None) => return, // client disconnected cleanly
            Err(e) => {
                tracing::warn!(error = %e, actor, "IPC frame error; closing connection");
                return;
            }
        };
        if let Some(authenticate) = authenticate.take() {
            let (authenticated_role, authenticated_actor) = authenticate();
            role = authenticated_role;
            actor = authenticated_actor;
            tracing::info!(actor = %actor, role = role.as_str(), "IPC client authenticated");
        }
        let actor = actor.as_str();
        if !limiter.allow(ei_telemetry::now_ms()) {
            tracing::warn!(actor, "IPC rate limit exceeded; closing connection");
            return;
        }
        let Some(operation) = operation_for_kind(&envelope.kind) else {
            tracing::warn!(kind = %envelope.kind, actor, "unknown IPC message kind");
            return;
        };
        if !authorize(role, operation) {
            tracing::warn!(actor, operation, "IPC operation not authorized for role");
            return;
        }
        if !handshaken && envelope.kind != message_kinds::HANDSHAKE_REQUEST {
            tracing::warn!(actor, "IPC message before handshake; closing");
            return;
        }
        let write_result = match envelope.kind.as_str() {
            message_kinds::HANDSHAKE_REQUEST => {
                match decode_payload::<HandshakeRequest>(&envelope) {
                    Ok(request) => {
                        let response = validate_handshake(&request);
                        handshaken = response.accepted;
                        write_message_chunked(
                            stream,
                            message_kinds::HANDSHAKE_RESPONSE,
                            &response,
                            max_frame_bytes,
                            max_response_bytes,
                        )
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "bad handshake payload");
                        return;
                    }
                }
            }
            message_kinds::QUERY_REQUEST => match decode_payload::<QueryRequest>(&envelope) {
                Ok(request) => {
                    let response = runtime
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .handle_query(&request, role);
                    write_message_chunked(
                        stream,
                        message_kinds::QUERY_RESPONSE,
                        &response,
                        max_frame_bytes,
                        max_response_bytes,
                    )
                }
                Err(e) => {
                    tracing::warn!(error = %e, "bad query payload");
                    return;
                }
            },
            message_kinds::HEALTH_REQUEST => {
                let _ = decode_payload::<HealthRequest>(&envelope);
                let response: HealthResponse = runtime
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .health_response();
                write_message_chunked(
                    stream,
                    message_kinds::HEALTH_RESPONSE,
                    &response,
                    max_frame_bytes,
                    max_response_bytes,
                )
            }
            message_kinds::SUBSCRIBE_REQUEST => match decode_payload::<SubscribeRequest>(&envelope)
            {
                Ok(request) => {
                    // Replay after the cursor, then keep the connection
                    // open for live notifications in the transport loop.
                    let events = runtime
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .events_since(
                            &request.cursor_event_id,
                            ei_agent_runtime::DEFAULT_QUERY_LIMIT,
                        );
                    let mut result = Ok(());
                    for event in events {
                        let notification = ei_ipc_server::EventNotification {
                            event_json: serde_json::to_string(&event)
                                .unwrap_or_else(|_| "{}".into()),
                            replay_complete: false,
                        };
                        result = write_message_chunked(
                            stream,
                            message_kinds::EVENT_NOTIFICATION,
                            &notification,
                            max_frame_bytes,
                            max_response_bytes,
                        );
                        if result.is_err() {
                            break;
                        }
                    }
                    if result.is_ok() {
                        // Terminator: bounds one cursor-replay batch so
                        // clients never block waiting for an end marker.
                        // The connection stays open for the next request.
                        let terminator = ei_ipc_server::EventNotification {
                            event_json: String::new(),
                            replay_complete: true,
                        };
                        result = write_message_chunked(
                            stream,
                            message_kinds::EVENT_NOTIFICATION,
                            &terminator,
                            max_frame_bytes,
                            max_response_bytes,
                        );
                    }
                    result
                }
                Err(e) => {
                    tracing::warn!(error = %e, "bad subscribe payload");
                    return;
                }
            },
            message_kinds::CONTROL_REQUEST => match decode_payload::<ControlRequest>(&envelope) {
                Ok(request) => {
                    let response = runtime
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .handle_control(&request, role, actor);
                    write_message_chunked(
                        stream,
                        message_kinds::CONTROL_RESPONSE,
                        &response,
                        max_frame_bytes,
                        max_response_bytes,
                    )
                }
                Err(e) => {
                    tracing::warn!(error = %e, "bad control payload");
                    return;
                }
            },
            _ => return,
        };
        if let Err(e) = write_result {
            tracing::warn!(error = %e, actor, "IPC write failed; closing connection");
            return;
        }
        if stream.flush().is_err() {
            return;
        }
    }
}

mod platform {
    use super::*;

    #[cfg(windows)]
    pub fn serve(
        runtime: Arc<Mutex<AgentRuntime>>,
        config: &AppConfig,
        stop: Arc<AtomicBool>,
    ) -> ServiceResult<()> {
        super::windows_impl::serve(runtime, config, stop)
    }
    #[cfg(not(windows))]
    pub fn serve(
        runtime: Arc<Mutex<AgentRuntime>>,
        _config: &AppConfig,
        stop: Arc<AtomicBool>,
    ) -> ServiceResult<()> {
        tracing::warn!(
            "named-pipe IPC is Windows-only; running agent collectors with IPC disabled on this platform"
        );
        let mut guard = runtime.lock().unwrap_or_else(|p| p.into_inner());
        guard.run_loop(stop);
        Ok(())
    }

    #[cfg(windows)]
    pub fn install(config: &AppConfig) -> ServiceResult<()> {
        super::windows_impl::install(config)
    }
    #[cfg(not(windows))]
    pub fn install(_config: &AppConfig) -> ServiceResult<()> {
        Err(ServiceError::Unavailable(
            "service installation requires Windows SCM".into(),
        ))
    }

    #[cfg(windows)]
    pub fn uninstall() -> ServiceResult<()> {
        super::windows_impl::uninstall()
    }
    #[cfg(not(windows))]
    pub fn uninstall() -> ServiceResult<()> {
        Err(ServiceError::Unavailable(
            "service uninstall requires Windows SCM".into(),
        ))
    }

    #[cfg(windows)]
    pub fn start() -> ServiceResult<()> {
        super::windows_impl::start()
    }
    #[cfg(not(windows))]
    pub fn start() -> ServiceResult<()> {
        Err(ServiceError::Unavailable(
            "service start requires Windows SCM".into(),
        ))
    }

    #[cfg(windows)]
    pub fn stop() -> ServiceResult<()> {
        super::windows_impl::stop()
    }
    #[cfg(not(windows))]
    pub fn stop() -> ServiceResult<()> {
        Err(ServiceError::Unavailable(
            "service stop requires Windows SCM".into(),
        ))
    }

    #[cfg(windows)]
    pub fn status() -> ServiceResult<String> {
        super::windows_impl::status()
    }
    #[cfg(not(windows))]
    pub fn status() -> ServiceResult<String> {
        Err(ServiceError::Unavailable(
            "service status requires Windows SCM".into(),
        ))
    }
}

#[cfg(windows)]
mod windows_impl;

#[cfg(test)]
mod tests {
    use super::*;
    use ei_configuration::AppConfig;
    use ei_ipc_server::{
        message_kinds, write_message, Envelope, HandshakeRequest, QueryRequest, PROTOCOL_VERSION,
    };
    use std::io::Cursor;

    #[test]
    fn cli_parsing() {
        let cli = parse_args(&["install".into(), "--yes".into()]).unwrap();
        assert_eq!(cli.command, Command::Install);
        assert!(cli.yes);
        let cli = parse_args(&["--config".into(), "a.toml".into(), "console".into()]).unwrap();
        assert_eq!(cli.config_path, Some(PathBuf::from("a.toml")));
        assert!(parse_args(&["bogus".into()]).is_err());
        // Privileged without --yes is refused before touching the platform.
        let cli = parse_args(&["install".into()]).unwrap();
        assert!(matches!(run(cli), Err(ServiceError::ConfirmationRequired)));
    }

    #[test]
    fn connection_requires_handshake_and_answers_query() {
        let config = AppConfig {
            database_path: ":memory:".into(),
            ..Default::default()
        };
        let runtime = Arc::new(Mutex::new(
            AgentRuntime::with_store(
                config,
                ei_storage_sqlite::EventStore::open_in_memory().unwrap(),
            )
            .unwrap(),
        ));
        // Build a client stream: handshake + status query, then EOF.
        let mut wire = Vec::new();
        write_message(
            &mut wire,
            message_kinds::HANDSHAKE_REQUEST,
            &HandshakeRequest {
                client_name: "test".into(),
                protocol_version: PROTOCOL_VERSION,
            },
            1_000_000,
        )
        .unwrap();
        write_message(
            &mut wire,
            message_kinds::QUERY_REQUEST,
            &QueryRequest {
                request_id: "q1".into(),
                kind: "status".into(),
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
            1_000_000,
        )
        .unwrap();
        struct Duplex {
            read: Cursor<Vec<u8>>,
            written: Vec<u8>,
        }
        impl Read for Duplex {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                self.read.read(buf)
            }
        }
        impl Write for Duplex {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.written.extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut duplex = Duplex {
            read: Cursor::new(wire),
            written: Vec::new(),
        };
        serve_connection(
            &mut duplex,
            &runtime,
            || (Role::Reader, "tester".to_string()),
            1_000_000,
            8_000_000,
            100,
        );
        // Two response frames must have been written.
        let mut cursor = Cursor::new(duplex.written);
        let first: Envelope = read_frame(&mut cursor, 1_000_000).unwrap().unwrap();
        assert_eq!(first.kind, message_kinds::HANDSHAKE_RESPONSE);
        let second: Envelope = read_frame(&mut cursor, 1_000_000).unwrap().unwrap();
        assert_eq!(second.kind, message_kinds::QUERY_RESPONSE);
    }
}
