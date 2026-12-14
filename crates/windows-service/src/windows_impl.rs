//! Windows implementation: named-pipe server with ACL + client-token role
//! mapping, SCM install/uninstall/start/stop/status with recovery options,
//! and Service Control Manager hosting via the `windows-service` crate.
//! All `unsafe` is confined here.

use super::*;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::Ordering;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_BROKEN_PIPE, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED,
    HANDLE, HLOCAL,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, IsWellKnownSid, LookupAccountSidW, RevertToSelf, TokenGroups, TokenUser,
    WinBuiltinAdministratorsSid, WinLocalSystemSid, SECURITY_ATTRIBUTES, TOKEN_GROUPS, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, ImpersonateNamedPipeClient,
    PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, CloseServiceHandle, ControlService, CreateServiceW, DeleteService,
    OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, StartServiceW, SC_ACTION,
    SC_ACTION_RESTART, SC_HANDLE, SC_MANAGER_ALL_ACCESS, SC_STATUS_PROCESS_INFO,
    SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_DESCRIPTION,
    SERVICE_CONFIG_FAILURE_ACTIONS, SERVICE_CONTROL_STOP, SERVICE_DESCRIPTIONW,
    SERVICE_ERROR_NORMAL, SERVICE_FAILURE_ACTIONSW, SERVICE_RUNNING, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STATUS_PROCESS, SERVICE_STOPPED, SERVICE_STOP_PENDING,
    SERVICE_WIN32_OWN_PROCESS,
};
use windows::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

/// Pipe DACL (SDDL): full access for SYSTEM and Administrators, read/write
/// for interactive users (the desktop app). No Everyone/Anonymous access —
/// authentication is the pipe ACL plus the client-token role check.
const PIPE_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)";
/// Service failure recovery: restart after 5 s, then 10 s, then 30 s;
/// failure count resets after one day without failure.
const RECOVERY_DELAYS_MS: [u32; 3] = [5_000, 10_000, 30_000];
const RECOVERY_RESET_PERIOD_SECS: u32 = 24 * 60 * 60;
/// Account-name buffer for LookupAccountSidW.
const NAME_BUFFER_CHARS: usize = 256;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn msg_err(what: &str, e: windows::core::Error) -> ServiceError {
    ServiceError::Message(format!("{what}: {e}"))
}

// ---------------------------------------------------------------------------
// Named pipe server
// ---------------------------------------------------------------------------

struct PipeHandle(HANDLE);
// A connected pipe handle is owned by exactly one client thread.
unsafe impl Send for PipeHandle {}
impl Drop for PipeHandle {
    fn drop(&mut self) {
        // SAFETY: handle came from CreateNamedPipeW and is closed once.
        unsafe {
            let _ = DisconnectNamedPipe(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Converts a windows-rs HRESULT back to the Win32 error code it wraps
/// (0x8007006D -> 109 ERROR_BROKEN_PIPE). Passing the HRESULT itself to
/// `io::Error::from_raw_os_error` produced the meaningless negative
/// "os error -2147024787" in alpha.2 service logs.
fn win32_code(e: &windows::core::Error) -> i32 {
    e.code().0 & 0xffff
}

fn win32_io_error(e: windows::core::Error) -> std::io::Error {
    std::io::Error::from_raw_os_error(win32_code(&e))
}

impl Read for PipeHandle {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut read = 0u32;
        // SAFETY: buf/read describe the same call; handle is a connected pipe.
        let result = unsafe { ReadFile(self.0, Some(buf), Some(&mut read), None) };
        match result {
            Ok(()) => Ok(read as usize),
            // A named-pipe client that closes between frames makes the
            // server's next ReadFile fail with ERROR_BROKEN_PIPE (or
            // ERROR_PIPE_NOT_CONNECTED if it closed before connecting
            // fully), not return 0. That is a clean disconnect at a frame
            // boundary, so report EOF; read_frame still errors if this
            // happens mid-frame. Alpha.2 logged every normal one-query
            // desktop connection as an "IPC frame error" WARN.
            Err(e)
                if win32_code(&e) == ERROR_BROKEN_PIPE.0 as i32
                    || win32_code(&e) == ERROR_PIPE_NOT_CONNECTED.0 as i32 =>
            {
                Ok(0)
            }
            Err(e) => Err(win32_io_error(e)),
        }
    }
}

impl Write for PipeHandle {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut written = 0u32;
        // SAFETY: as ReadFile above.
        let result = unsafe { WriteFile(self.0, Some(buf), Some(&mut written), None) };
        match result {
            Ok(()) => Ok(written as usize),
            Err(e) => Err(win32_io_error(e)),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn create_pipe_instance(pipe_name: &str) -> ServiceResult<PipeHandle> {
    let name = wide(pipe_name);
    let sddl = wide(PIPE_SDDL);
    let mut descriptor = windows::Win32::Security::PSECURITY_DESCRIPTOR::default();
    // SAFETY: sddl is NUL-terminated; descriptor is a valid out-pointer and
    // freed with LocalFree after CreateNamedPipeW copies it.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
    }
    .map_err(|e| msg_err("building pipe security descriptor", e))?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: name/attributes outlive the call.
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            MAX_PIPE_CLIENTS,
            PIPE_BUFFER_BYTES,
            PIPE_BUFFER_BYTES,
            0,
            Some(&attributes),
        )
    };
    // SAFETY: descriptor came from ConvertString... and is freed once.
    unsafe {
        let _ = LocalFree(HLOCAL(descriptor.0));
    }
    if handle.is_invalid() {
        return Err(ServiceError::Message(format!(
            "CreateNamedPipeW({pipe_name}) failed: {}",
            windows::core::Error::from_win32()
        )));
    }
    Ok(PipeHandle(handle))
}

/// Authenticate the connected client: impersonate, read its token, map
/// group membership to a role. Administrators/System → Admin; any other
/// authenticated interactive user → Reader (control requires Admin, so a
/// plain desktop user can observe but not control — plan §13.4).
fn authenticate_client(pipe: HANDLE) -> ServiceResult<(Role, String)> {
    // SAFETY: pipe is connected; impersonation is reverted on every path.
    unsafe { ImpersonateNamedPipeClient(pipe) }
        .map_err(|e| msg_err("ImpersonateNamedPipeClient", e))?;
    let result = client_role_and_name();
    // SAFETY: reverting our own impersonation.
    unsafe {
        let _ = RevertToSelf();
    }
    result
}

fn client_role_and_name() -> ServiceResult<(Role, String)> {
    let mut token = HANDLE::default();
    // SAFETY: token is a valid out-pointer; we are impersonating the client.
    unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) }
        .map_err(|e| msg_err("OpenThreadToken", e))?;
    let token = PipeHandle(token);
    let mut role = Role::Reader;
    if let Some(groups) = token_information(token.0, TokenGroups) {
        // SAFETY: buffer head is TOKEN_GROUPS; Groups array follows inline
        // with GroupCount entries inside the same allocation.
        let (count, first) = unsafe {
            let header = &*(groups.as_ptr() as *const TOKEN_GROUPS);
            (header.GroupCount, header.Groups.as_ptr())
        };
        for i in 0..count {
            // SAFETY: i < GroupCount, entries are inside the buffer.
            let sid = unsafe { (*first.add(i as usize)).Sid };
            // SAFETY: sid points inside the token-information buffer.
            let is_admin = unsafe { IsWellKnownSid(sid, WinBuiltinAdministratorsSid) }.as_bool()
                || unsafe { IsWellKnownSid(sid, WinLocalSystemSid) }.as_bool();
            if is_admin {
                role = Role::Admin;
                break;
            }
        }
    }
    let actor = token_information(token.0, TokenUser)
        .and_then(|buf| {
            // SAFETY: buffer head is TOKEN_USER with an in-buffer SID.
            let sid = unsafe { (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid };
            let mut name = vec![0u16; NAME_BUFFER_CHARS];
            let mut name_len = name.len() as u32;
            let mut domain = vec![0u16; NAME_BUFFER_CHARS];
            let mut domain_len = domain.len() as u32;
            let mut use_type = Default::default();
            // SAFETY: buffers/lengths match; sid valid for the call.
            unsafe {
                LookupAccountSidW(
                    PCWSTR::null(),
                    sid,
                    PWSTR(name.as_mut_ptr()),
                    &mut name_len,
                    PWSTR(domain.as_mut_ptr()),
                    &mut domain_len,
                    &mut use_type,
                )
            }
            .ok()?;
            let name = String::from_utf16_lossy(&name[..name_len as usize]);
            let domain = String::from_utf16_lossy(&domain[..domain_len as usize]);
            Some(if domain.is_empty() {
                name
            } else {
                format!(r"{domain}\{name}")
            })
        })
        .unwrap_or_else(|| "unknown-client".to_string());
    Ok((role, actor))
}

fn token_information(
    token: HANDLE,
    class: windows::Win32::Security::TOKEN_INFORMATION_CLASS,
) -> Option<Vec<u8>> {
    let mut needed = 0u32;
    // SAFETY: null buffer + zero length is the documented size probe.
    let _ = unsafe { GetTokenInformation(token, class, None, 0, &mut needed) };
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: buf has exactly the probed length.
    unsafe {
        GetTokenInformation(
            token,
            class,
            Some(buf.as_mut_ptr() as *mut c_void),
            needed,
            &mut needed,
        )
    }
    .ok()?;
    Some(buf)
}

pub fn serve(
    runtime: Arc<Mutex<AgentRuntime>>,
    config: &AppConfig,
    stop: Arc<AtomicBool>,
) -> ServiceResult<()> {
    // Collector poll loop on its own thread; pipe accept loop here.
    let poll_runtime = runtime.clone();
    let poll_stop = stop.clone();
    let poll_thread = std::thread::spawn(move || {
        let interval = std::time::Duration::from_millis(250);
        while !poll_stop.load(Ordering::SeqCst) {
            {
                let mut guard = poll_runtime.lock().unwrap_or_else(|p| p.into_inner());
                guard.tick();
            }
            std::thread::sleep(interval);
        }
    });
    tracing::info!(pipe = %config.pipe_name, "IPC named pipe listening");
    let mut client_threads = Vec::new();
    while !stop.load(Ordering::SeqCst) {
        let pipe = create_pipe_instance(&config.pipe_name)?;
        // SAFETY: pipe is a fresh server instance; blocks until a client
        // connects (or the handle is closed at shutdown).
        let connected = unsafe { ConnectNamedPipe(pipe.0, None) };
        if let Err(e) = connected {
            if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                tracing::warn!(error = %e, "ConnectNamedPipe failed");
                continue;
            }
        }
        let runtime = runtime.clone();
        let max_frame = config.ipc_max_message_bytes;
        let max_response = config.ipc_max_response_bytes;
        let rate = config.ipc_rate_limit_per_sec;
        client_threads.push(std::thread::spawn(move || {
            let mut pipe = pipe;
            // Authentication is deferred until serve_connection has read
            // the first (handshake) frame: ImpersonateNamedPipeClient
            // fails with 0x80070558 before any data has been read from
            // the pipe. On authentication failure the client keeps the
            // least-privilege Reader role (the pipe ACL already limits
            // who can connect; control still requires Admin).
            let handle = pipe.0;
            serve_connection(
                &mut pipe,
                &runtime,
                move || match authenticate_client(handle) {
                    Ok(pair) => pair,
                    Err(e) => {
                        tracing::warn!(
                            error = %e,
                            "pipe client authentication failed; continuing as Reader"
                        );
                        (Role::Reader, "unknown-client".to_string())
                    }
                },
                max_frame,
                max_response,
                rate,
            );
        }));
        client_threads.retain(|t| !t.is_finished());
    }
    let _ = poll_thread.join();
    Ok(())
}

// ---------------------------------------------------------------------------
// SCM lifecycle
// ---------------------------------------------------------------------------

struct ScHandle(SC_HANDLE);
impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: handle came from SCM open/create and is closed once.
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn open_scm() -> ServiceResult<ScHandle> {
    // SAFETY: null machine/database = local SCM.
    let handle = unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_ALL_ACCESS) }
        .map_err(|e| msg_err("OpenSCManagerW (elevation required)", e))?;
    Ok(ScHandle(handle))
}

fn open_service(scm: &ScHandle) -> ServiceResult<ScHandle> {
    let name = wide(SERVICE_NAME);
    // SAFETY: name is NUL-terminated; scm is live.
    let handle = unsafe { OpenServiceW(scm.0, PCWSTR(name.as_ptr()), SERVICE_ALL_ACCESS) }
        .map_err(|e| msg_err("OpenServiceW", e))?;
    Ok(ScHandle(handle))
}

/// The service binary sits next to the installer; when the service binary
/// itself runs install, it registers itself.
fn service_binary_path() -> ServiceResult<PathBuf> {
    let exe =
        std::env::current_exe().map_err(|e| ServiceError::Message(format!("current_exe: {e}")))?;
    let file_name = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if file_name.contains("service") {
        return Ok(exe);
    }
    let sibling = exe.with_file_name("endpoint-intelligence-service.exe");
    if sibling.is_file() {
        Ok(sibling)
    } else {
        Err(ServiceError::Message(format!(
            "service binary not found next to installer (expected {})",
            sibling.display()
        )))
    }
}

pub fn install(config: &AppConfig) -> ServiceResult<()> {
    let scm = open_scm()?;
    let binary = service_binary_path()?;
    // Quoted path + service-mode argument; config path is not baked in —
    // the service loads defaults/env unless EI config is deployed.
    let command_line = format!("\"{}\" service", binary.display());
    let name = wide(SERVICE_NAME);
    let display = wide(SERVICE_DISPLAY_NAME);
    let command = wide(&command_line);
    let account = wide(&config.service_account);
    // SAFETY: all strings NUL-terminated and outlive the call. Account is
    // the configured least-privilege identity (default LocalService);
    // built-in service accounts take no password.
    let service = unsafe {
        CreateServiceW(
            scm.0,
            PCWSTR(name.as_ptr()),
            PCWSTR(display.as_ptr()),
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            PCWSTR(command.as_ptr()),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR(account.as_ptr()),
            PCWSTR::null(),
        )
    }
    .map_err(|e| msg_err("CreateServiceW", e))?;
    let service = ScHandle(service);
    // Description + recovery options (restart with backoff).
    let mut description_text = wide(SERVICE_DESCRIPTION);
    let description = SERVICE_DESCRIPTIONW {
        lpDescription: PWSTR(description_text.as_mut_ptr()),
    };
    // SAFETY: description/text outlive the call.
    unsafe {
        let _ = ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some(&description as *const _ as *const c_void),
        );
    }
    let mut actions: Vec<SC_ACTION> = RECOVERY_DELAYS_MS
        .iter()
        .map(|delay| SC_ACTION {
            Type: SC_ACTION_RESTART,
            Delay: *delay,
        })
        .collect();
    let failure_actions = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: RECOVERY_RESET_PERIOD_SECS,
        lpRebootMsg: PWSTR::null(),
        lpCommand: PWSTR::null(),
        cActions: actions.len() as u32,
        lpsaActions: actions.as_mut_ptr(),
    };
    // SAFETY: failure_actions/actions outlive the call.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            Some(&failure_actions as *const _ as *const c_void),
        )
    }
    .map_err(|e| msg_err("setting service recovery options", e))?;
    tracing::info!(
        account = %config.service_account,
        "service installed (auto-start, restart-on-failure)"
    );
    Ok(())
}

pub fn uninstall() -> ServiceResult<()> {
    let scm = open_scm()?;
    let service = open_service(&scm)?;
    let mut status = SERVICE_STATUS::default();
    // SAFETY: status is a valid out-pointer; stopping before delete.
    unsafe {
        let _ = ControlService(service.0, SERVICE_CONTROL_STOP, &mut status);
    }
    // SAFETY: service handle is live.
    unsafe { DeleteService(service.0) }.map_err(|e| msg_err("DeleteService", e))?;
    Ok(())
}

pub fn start() -> ServiceResult<()> {
    let scm = open_scm()?;
    let service = open_service(&scm)?;
    // SAFETY: no start arguments.
    unsafe { StartServiceW(service.0, None) }.map_err(|e| msg_err("StartServiceW", e))
}

pub fn stop() -> ServiceResult<()> {
    let scm = open_scm()?;
    let service = open_service(&scm)?;
    let mut status = SERVICE_STATUS::default();
    // SAFETY: status is a valid out-pointer.
    unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) }
        .map_err(|e| msg_err("ControlService(stop)", e))
}

pub fn status() -> ServiceResult<String> {
    let scm = open_scm()?;
    let service = open_service(&scm)?;
    let mut buf = vec![0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
    let mut needed = 0u32;
    // SAFETY: buf/needed describe the same allocation.
    unsafe {
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut buf),
            &mut needed,
        )
    }
    .map_err(|e| msg_err("QueryServiceStatusEx", e))?;
    // SAFETY: QueryServiceStatusEx filled the struct in buf.
    let state = unsafe { (*(buf.as_ptr() as *const SERVICE_STATUS_PROCESS)).dwCurrentState };
    Ok(match state {
        SERVICE_STOPPED => "stopped",
        SERVICE_START_PENDING => "start_pending",
        SERVICE_STOP_PENDING => "stop_pending",
        SERVICE_RUNNING => "running",
        _ => "other",
    }
    .to_string())
}

// ---------------------------------------------------------------------------
// SCM hosting (windows-service crate)
// ---------------------------------------------------------------------------

static SERVICE_STOP: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
static SERVICE_CONFIG: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

windows_service::define_windows_service!(ffi_service_main, service_main);

fn service_main(_arguments: Vec<std::ffi::OsString>) {
    use windows_service::service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType,
    };
    use windows_service::service_control_handler::{self, ServiceControlHandlerResult};

    let stop = SERVICE_STOP
        .get_or_init(|| Arc::new(AtomicBool::new(false)))
        .clone();
    let handler_stop = stop.clone();
    let status_handle =
        match service_control_handler::register(SERVICE_NAME, move |control| match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                handler_stop.store(true, Ordering::SeqCst);
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }) {
            Ok(handle) => handle,
            Err(e) => {
                tracing::error!(error = %e, "registering service control handler failed");
                return;
            }
        };
    let set_status = |state: ServiceState| {
        let _ = status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
            exit_code: ServiceExitCode::Win32(0),
            checkpoint: 0,
            wait_hint: std::time::Duration::from_secs(10),
            process_id: None,
        });
    };
    set_status(ServiceState::Running);
    let cli = Cli {
        command: Command::Service,
        config_path: SERVICE_CONFIG.get().cloned().flatten(),
        yes: false,
    };
    let result = (|| -> ServiceResult<()> {
        let config = load_config(&cli)?;
        let runtime =
            AgentRuntime::new(config.clone()).map_err(|e| ServiceError::Message(e.to_string()))?;
        serve(Arc::new(Mutex::new(runtime)), &config, stop)
    })();
    if let Err(e) = result {
        tracing::error!(error = %e, "service runtime failed");
    }
    set_status(ServiceState::Stopped);
}

pub fn run_service_mode(cli: &Cli) -> ServiceResult<()> {
    let _ = SERVICE_CONFIG.set(cli.config_path.clone());
    windows_service::service_dispatcher::start(SERVICE_NAME, ffi_service_main)
        .map_err(|e| ServiceError::Message(format!("service dispatcher: {e}")))
}

// Keep OsStrExt import used on all feature combinations.
#[allow(dead_code)]
fn _os_str_ext_anchor(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().collect()
}
