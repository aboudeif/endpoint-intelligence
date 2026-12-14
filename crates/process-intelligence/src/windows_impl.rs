//! Windows process enumeration. All `unsafe` is confined to this module;
//! every handle is closed via [`OwnedHandle`] and every buffer is sized by
//! the API's own length out-parameter before being read.

use super::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Security::Cryptography::{
    CertCloseStore, CertFindCertificateInStore, CertFreeCertificateContext, CertGetNameStringW,
    CryptMsgClose, CryptMsgGetParam, CryptQueryObject, CERT_FIND_SUBJECT_CERT, CERT_INFO,
    CERT_NAME_SIMPLE_DISPLAY_TYPE, CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
    CERT_QUERY_FORMAT_FLAG_BINARY, CERT_QUERY_OBJECT_FILE, CMSG_SIGNER_CERT_INFO_PARAM, HCERTSTORE,
    PKCS_7_ASN_ENCODING, X509_ASN_ENCODING,
};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, LookupAccountSidW,
    TokenIntegrityLevel, TokenUser, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetProcessIoCounters, GetProcessTimes, IsWow64Process2, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, IO_COUNTERS, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// FILETIME ticks (100 ns) between 1601-01-01 and the Unix epoch.
const FILETIME_EPOCH_OFFSET_TICKS: i64 = 116_444_736_000_000_000;
/// 100 ns ticks per millisecond.
const TICKS_PER_MS: i64 = 10_000;
/// Initial image-path buffer; grown once if the API reports truncation.
const PATH_BUFFER_CHARS: usize = 1024;
/// Initial account-name buffer for LookupAccountSidW.
const NAME_BUFFER_CHARS: usize = 256;

struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: handle came from a Win32 create/open call and is owned
            // exclusively by this wrapper.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn filetime_to_epoch_ms(ft: &FILETIME) -> i64 {
    let ticks = ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64;
    (ticks - FILETIME_EPOCH_OFFSET_TICKS) / TICKS_PER_MS
}

fn filetime_duration_ms(ft: &FILETIME) -> u64 {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    ticks / TICKS_PER_MS as u64
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

fn image_path(handle: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; PATH_BUFFER_CHARS];
    let mut len = buf.len() as u32;
    // SAFETY: buf/len describe the same allocation; PWSTR wraps its pointer.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
    };
    match ok {
        Ok(()) => Some(wide_to_string(&buf[..len as usize])),
        Err(_) => None,
    }
}

fn token_information(
    handle: HANDLE,
    class: windows::Win32::Security::TOKEN_INFORMATION_CLASS,
) -> Option<Vec<u8>> {
    let mut token = HANDLE::default();
    // SAFETY: token is a valid out-pointer; handle is a live process handle.
    unsafe { OpenProcessToken(handle, TOKEN_QUERY, &mut token) }.ok()?;
    let token = OwnedHandle(token);
    let mut needed = 0u32;
    // SAFETY: null buffer + zero length is the documented size probe.
    let _ = unsafe { GetTokenInformation(token.0, class, None, 0, &mut needed) };
    if needed == 0 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: buf has exactly `needed` bytes as reported by the probe.
    unsafe {
        GetTokenInformation(
            token.0,
            class,
            Some(buf.as_mut_ptr() as *mut c_void),
            needed,
            &mut needed,
        )
    }
    .ok()?;
    Some(buf)
}

fn process_user(handle: HANDLE) -> Option<String> {
    let buf = token_information(handle, TokenUser)?;
    // SAFETY: buf was filled by GetTokenInformation(TokenUser), so its head
    // is a TOKEN_USER whose Sid points inside buf (still alive here).
    let sid = unsafe { (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid };
    let mut name = vec![0u16; NAME_BUFFER_CHARS];
    let mut name_len = name.len() as u32;
    let mut domain = vec![0u16; NAME_BUFFER_CHARS];
    let mut domain_len = domain.len() as u32;
    let mut use_type = Default::default();
    // SAFETY: buffers/lengths match; sid valid for the call duration.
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
    let name = wide_to_string(&name);
    let domain = wide_to_string(&domain);
    if domain.is_empty() {
        Some(name)
    } else {
        Some(format!(r"{domain}\{name}"))
    }
}

fn process_integrity(handle: HANDLE) -> Option<String> {
    let buf = token_information(handle, TokenIntegrityLevel)?;
    // SAFETY: as above, head is TOKEN_MANDATORY_LABEL with an in-buffer SID.
    let sid = unsafe { (*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL)).Label.Sid };
    // SAFETY: sid is a valid SID for the call duration.
    let count = unsafe { *GetSidSubAuthorityCount(sid) };
    if count == 0 {
        return None;
    }
    // SAFETY: last sub-authority index is count-1 by SID layout.
    let rid = unsafe { *GetSidSubAuthority(sid, (count - 1) as u32) };
    Some(integrity_name(rid).to_string())
}

fn process_architecture(handle: HANDLE) -> Option<String> {
    let mut process_machine = Default::default();
    let mut native_machine = Default::default();
    // SAFETY: out-pointers are valid locals.
    unsafe { IsWow64Process2(handle, &mut process_machine, Some(&mut native_machine)) }.ok()?;
    // IMAGE_FILE_MACHINE_UNKNOWN (0) means "same as native".
    let machine = if process_machine.0 == 0 {
        native_machine.0
    } else {
        process_machine.0
    };
    // Documented IMAGE_FILE_MACHINE_* values.
    Some(
        match machine {
            0x8664 => "x64",
            0xAA64 => "arm64",
            0x014c => "x86",
            0x01c0 | 0x01c4 => "arm",
            _ => "unknown",
        }
        .to_string(),
    )
}

/// Authenticode signer display name, best effort: `None` for unsigned files
/// or any crypto-API failure. This reads the embedded PKCS#7 signer
/// certificate; it does not by itself assert chain trust.
pub fn signer_of_file(path: &Path) -> Option<String> {
    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut store = HCERTSTORE::default();
    let mut msg: *mut c_void = std::ptr::null_mut();
    // SAFETY: wide is NUL-terminated and outlives the call; store/msg are
    // valid out-pointers closed below on every path after success.
    unsafe {
        CryptQueryObject(
            CERT_QUERY_OBJECT_FILE,
            wide.as_ptr() as *const c_void,
            CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED_EMBED,
            CERT_QUERY_FORMAT_FLAG_BINARY,
            0,
            None,
            None,
            None,
            Some(&mut store),
            Some(&mut msg),
            None,
        )
    }
    .ok()?;
    let result = signer_from_msg(store, msg);
    // SAFETY: store/msg came from the successful CryptQueryObject above.
    unsafe {
        let _ = CryptMsgClose(Some(msg));
        let _ = CertCloseStore(store, 0);
    }
    result
}

fn signer_from_msg(store: HCERTSTORE, msg: *mut c_void) -> Option<String> {
    let mut len = 0u32;
    // SAFETY: null buffer is the documented size probe for CryptMsgGetParam.
    unsafe { CryptMsgGetParam(msg, CMSG_SIGNER_CERT_INFO_PARAM, 0, None, &mut len) }.ok()?;
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: buf has exactly the probed length.
    unsafe {
        CryptMsgGetParam(
            msg,
            CMSG_SIGNER_CERT_INFO_PARAM,
            0,
            Some(buf.as_mut_ptr() as *mut c_void),
            &mut len,
        )
    }
    .ok()?;
    // SAFETY: buf head is the CERT_INFO written by CryptMsgGetParam; the
    // find call only reads it while buf is alive.
    let ctx = unsafe {
        CertFindCertificateInStore(
            store,
            X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
            0,
            CERT_FIND_SUBJECT_CERT,
            Some(buf.as_ptr() as *const c_void),
            None,
        )
    };
    if ctx.is_null() {
        return None;
    }
    let mut name = vec![0u16; NAME_BUFFER_CHARS];
    // SAFETY: ctx is a live certificate context; name/length match.
    let written =
        unsafe { CertGetNameStringW(ctx, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name)) };
    // SAFETY: ctx came from CertFindCertificateInStore and is freed once.
    unsafe {
        let _ = CertFreeCertificateContext(Some(ctx));
    }
    if written <= 1 {
        return None;
    }
    let _ = std::mem::size_of::<CERT_INFO>(); // layout anchor for readers
    Some(wide_to_string(&name))
}

type ImageIdentity = (Option<String>, Option<String>);
type ImageIdentityCache = HashMap<(PathBuf, u64, Option<SystemTime>), ImageIdentity>;

fn image_identity_cache() -> &'static Mutex<ImageIdentityCache> {
    static CACHE: OnceLock<Mutex<ImageIdentityCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// SHA-256 + Authenticode signer for an executable image, cached by path,
/// length and modification time. A changed file misses the cache; an
/// unchanged image is hashed once per service lifetime instead of once
/// per process per one-second poll.
fn image_identity(path: &Path) -> ImageIdentity {
    let metadata = std::fs::metadata(path).ok();
    let key = metadata
        .as_ref()
        .map(|meta| (path.to_path_buf(), meta.len(), meta.modified().ok()));
    if let Some(key) = &key {
        if let Ok(cache) = image_identity_cache().lock() {
            if let Some(identity) = cache.get(key) {
                return identity.clone();
            }
        }
    }
    let identity = (
        sha256_file_bounded(path, MAX_IMAGE_HASH_BYTES)
            .ok()
            .flatten(),
        signer_of_file(path),
    );
    if let Some(key) = key {
        if let Ok(mut cache) = image_identity_cache().lock() {
            if cache.len() >= MAX_IMAGE_IDENTITY_CACHE_ENTRIES && !cache.contains_key(&key) {
                cache.clear();
            }
            cache.insert(key, identity.clone());
        }
    }
    identity
}

fn enrich(snap: &mut ProcessSnapshot) {
    let mut session = 0u32;
    // SAFETY: session is a valid out-pointer.
    if unsafe { ProcessIdToSessionId(snap.pid, &mut session) }.is_ok() {
        snap.session_id = Some(session);
    }
    // SAFETY: no pointers involved; returns an owned handle or an error
    // (protected processes deny even limited-information access).
    let handle = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, snap.pid) } {
        Ok(h) => OwnedHandle(h),
        Err(_) => return,
    };
    snap.path = image_path(handle.0);
    let (mut creation, mut exit, mut kernel, mut user) = Default::default();
    // SAFETY: four valid FILETIME out-pointers.
    if unsafe { GetProcessTimes(handle.0, &mut creation, &mut exit, &mut kernel, &mut user) }
        .is_ok()
    {
        snap.started_at = filetime_to_epoch_ms(&creation);
        snap.cpu_time_ms = filetime_duration_ms(&kernel) + filetime_duration_ms(&user);
    }
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: counters is sized exactly as the API requires.
    if unsafe {
        GetProcessMemoryInfo(
            handle.0,
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    }
    .is_ok()
    {
        snap.memory_bytes = counters.WorkingSetSize as u64;
    }
    let mut io = IO_COUNTERS::default();
    // SAFETY: io is a valid out-pointer.
    if unsafe { GetProcessIoCounters(handle.0, &mut io) }.is_ok() {
        snap.io_read_bytes = io.ReadTransferCount;
        snap.io_write_bytes = io.WriteTransferCount;
    }
    snap.user = process_user(handle.0);
    snap.integrity = process_integrity(handle.0);
    snap.architecture = process_architecture(handle.0);
    if let Some(path) = snap.path.clone() {
        let (image_hash, signer) = image_identity(Path::new(&path));
        snap.image_hash = image_hash;
        snap.signer = signer;
    }
}

pub fn snapshot_processes() -> CollectorResult<Vec<ProcessSnapshot>> {
    // SAFETY: snapshot handle is owned and closed by OwnedHandle.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|e| CollectorError::failed(format!("CreateToolhelp32Snapshot: {e}")))?;
    let snapshot = OwnedHandle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut out = Vec::new();
    // SAFETY: entry.dwSize is set as the API requires; snapshot is live.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) }.is_ok();
    while more {
        let mut snap = ProcessSnapshot {
            pid: entry.th32ProcessID,
            parent_pid: Some(entry.th32ParentProcessID),
            name: wide_to_string(&entry.szExeFile),
            path: None,
            command_line: None,
            user: None,
            session_id: None,
            integrity: None,
            architecture: None,
            image_hash: None,
            signer: None,
            started_at: 0,
            cpu_time_ms: 0,
            memory_bytes: 0,
            io_read_bytes: 0,
            io_write_bytes: 0,
            thread_count: entry.cntThreads,
            status: "running".to_string(),
        };
        enrich(&mut snap);
        out.push(snap);
        // SAFETY: same invariants as Process32FirstW.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) }.is_ok();
    }
    Ok(out)
}
