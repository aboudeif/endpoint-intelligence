//! Windows ETW session. All `unsafe` is confined here.
//!
//! Safety invariants:
//! - The properties buffer is an owned, 8-byte-aligned allocation sized for
//!   `EVENT_TRACE_PROPERTIES` plus the session name; offsets point inside it.
//! - The callback context is a boxed `SharedBuffer` leaked for exactly the
//!   session lifetime and reclaimed only after `ProcessTrace` has returned
//!   (thread joined), so the callback can never touch freed memory.
//! - The callback reads only `EVENT_RECORD` header fields, never user data.

use super::*;
use std::ffi::c_void;
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Diagnostics::Etw::{
    CloseTrace, ControlTraceW, EnableTraceEx2, OpenTraceW, ProcessTrace, QueryTraceW, StartTraceW,
    CONTROLTRACE_HANDLE, EVENT_CONTROL_CODE_ENABLE_PROVIDER, EVENT_RECORD,
    EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES,
    EVENT_TRACE_REAL_TIME_MODE, PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME,
    WNODE_FLAG_TRACED_GUID,
};

/// TRACE_LEVEL_INFORMATION: process start/stop are informational events.
const TRACE_LEVEL_INFORMATION: u8 = 4;
/// Match-any keyword: all provider keywords (header-only consumption).
const MATCH_ANY_KEYWORD: u64 = u64::MAX;
/// Wnode.ClientContext value selecting system-time (FILETIME) timestamps.
const CLIENT_CONTEXT_SYSTEM_TIME: u32 = 2;
/// FILETIME ticks between 1601 and the Unix epoch / ticks per ms.
const FILETIME_EPOCH_OFFSET_TICKS: i64 = 116_444_736_000_000_000;
const TICKS_PER_MS: i64 = 10_000;
/// Invalid PROCESSTRACE_HANDLE value per ETW documentation.
const INVALID_PROCESSTRACE_HANDLE: u64 = u64::MAX;

fn kernel_process_guid() -> GUID {
    // {22FB2CD6-0E7B-422B-A0C7-2FAD1FD0E716}, split per GUID field layout.
    GUID::from_values(
        0x22FB_2CD6,
        0x0E7B,
        0x422B,
        [0xA0, 0xC7, 0x2F, 0xAD, 0x1F, 0xD0, 0xE7, 0x16],
    )
}

/// Session GUID derived from the session name (FNV-1a over UTF-16 units):
/// stable across restarts, unique per configured name, no RNG needed.
fn session_guid(name: &str) -> GUID {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for unit in name.encode_utf16() {
        hash ^= unit as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    GUID::from_values(
        hash as u32,
        (hash >> 32) as u16,
        0x4000,
        [0x80, 0x00, 0x45, 0x49, 0x45, 0x54, 0x57, 0x00],
    )
}

struct PropertiesBuffer {
    words: Vec<u64>,
    name_wide: Vec<u16>,
}

impl PropertiesBuffer {
    fn new(session_name: &str) -> Self {
        let name_wide: Vec<u16> = session_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let total = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() + name_wide.len() * 2;
        let mut words = vec![0u64; total.div_ceil(8)];
        let props = words.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        // SAFETY: words is sized for the struct plus the name; all writes
        // stay inside the allocation, which outlives every API call.
        unsafe {
            (*props).Wnode.BufferSize = (words.len() * 8) as u32;
            (*props).Wnode.Guid = session_guid(session_name);
            (*props).Wnode.ClientContext = CLIENT_CONTEXT_SYSTEM_TIME;
            (*props).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            (*props).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
            (*props).LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
            let name_dst = (words.as_mut_ptr() as *mut u8)
                .add(std::mem::size_of::<EVENT_TRACE_PROPERTIES>())
                as *mut u16;
            std::ptr::copy_nonoverlapping(name_wide.as_ptr(), name_dst, name_wide.len());
        }
        Self { words, name_wide }
    }

    fn as_mut_ptr(&mut self) -> *mut EVENT_TRACE_PROPERTIES {
        self.words.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES
    }
    fn name_ptr(&self) -> PCWSTR {
        PCWSTR(self.name_wide.as_ptr())
    }
}

fn win32_err(what: &str, rc: WIN32_ERROR) -> CollectorError {
    if rc.0 == 5 {
        // ERROR_ACCESS_DENIED: real-time ETW needs elevation / Performance
        // Log Users membership for most providers.
        CollectorError::PermissionDenied(format!(
            "{what}: access denied (ETW session requires elevation or Performance Log Users)"
        ))
    } else {
        CollectorError::failed(format!("{what} failed with Win32 error {}", rc.0))
    }
}

unsafe extern "system" fn event_record_callback(record: *mut EVENT_RECORD) {
    if record.is_null() {
        return;
    }
    // SAFETY: ETW guarantees record and UserContext are valid for the call;
    // UserContext is the boxed SharedBuffer leaked in EtwSession::start.
    let (buffer, raw) = unsafe {
        let ctx = (*record).UserContext as *const SharedBuffer;
        if ctx.is_null() {
            return;
        }
        let header = &(*record).EventHeader;
        let ticks = header.TimeStamp;
        let occurred_at = if ticks > FILETIME_EPOCH_OFFSET_TICKS {
            (ticks - FILETIME_EPOCH_OFFSET_TICKS) / TICKS_PER_MS
        } else {
            0
        };
        (
            &*ctx,
            RawEtwEvent {
                provider_event_id: header.EventDescriptor.Id,
                pid: header.ProcessId,
                thread_id: header.ThreadId,
                occurred_at,
            },
        )
    };
    if let Ok(mut buf) = buffer.lock() {
        buf.push(raw);
    }
}

pub struct EtwSession {
    session_name: String,
    control_handle: CONTROLTRACE_HANDLE,
    thread: Option<std::thread::JoinHandle<()>>,
    context: *mut SharedBuffer,
}

// The session owns its thread and context; moving it between threads is safe
// because stop() joins before reclaiming the context.
unsafe impl Send for EtwSession {}

impl EtwSession {
    pub fn start(session_name: &str, buffer: SharedBuffer) -> CollectorResult<Self> {
        let mut props = PropertiesBuffer::new(session_name);
        let mut handle = CONTROLTRACE_HANDLE::default();
        // SAFETY: props/name outlive the call; handle is a valid out-pointer.
        let mut rc = unsafe { StartTraceW(&mut handle, props.name_ptr(), props.as_mut_ptr()) };
        if rc == ERROR_ALREADY_EXISTS {
            // A previous crashed run left the session behind; stop it by
            // name and retry once instead of failing forever.
            tracing::warn!(
                session = session_name,
                "ETW session already exists; stopping stale session"
            );
            let mut stop_props = PropertiesBuffer::new(session_name);
            // SAFETY: same invariants as StartTraceW above.
            unsafe {
                let _ = ControlTraceW(
                    CONTROLTRACE_HANDLE::default(),
                    stop_props.name_ptr(),
                    stop_props.as_mut_ptr(),
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            let mut retry_props = PropertiesBuffer::new(session_name);
            // SAFETY: same invariants as StartTraceW above.
            rc = unsafe {
                StartTraceW(
                    &mut handle,
                    retry_props.name_ptr(),
                    retry_props.as_mut_ptr(),
                )
            };
            props = retry_props;
        }
        if rc != ERROR_SUCCESS {
            return Err(win32_err("StartTraceW", rc));
        }
        let provider = kernel_process_guid();
        // SAFETY: handle is the live session; provider GUID is a local.
        let rc = unsafe {
            EnableTraceEx2(
                handle,
                &provider,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
                TRACE_LEVEL_INFORMATION,
                MATCH_ANY_KEYWORD,
                0,
                0,
                None,
            )
        };
        if rc != ERROR_SUCCESS {
            let mut stop_props = PropertiesBuffer::new(session_name);
            // SAFETY: stopping the session we just started.
            unsafe {
                let _ = ControlTraceW(
                    handle,
                    stop_props.name_ptr(),
                    stop_props.as_mut_ptr(),
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            return Err(win32_err("EnableTraceEx2", rc));
        }
        drop(props);

        let context = Box::into_raw(Box::new(buffer));
        let name_owned = session_name.to_string();
        // Pass the context address as usize: the box is only dereferenced
        // by the ETW callback and reclaimed after the thread joins.
        let context_addr = context as usize;
        let thread = std::thread::spawn(move || {
            let context = context_addr as *mut SharedBuffer;
            let name_wide: Vec<u16> = name_owned
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut logfile = EVENT_TRACE_LOGFILEW {
                LoggerName: PWSTR(name_wide.as_ptr() as *mut u16),
                Context: context as *mut c_void,
                ..Default::default()
            };
            logfile.Anonymous1.ProcessTraceMode =
                PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            logfile.Anonymous2.EventRecordCallback = Some(event_record_callback);
            // SAFETY: logfile/name_wide live until ProcessTrace returns.
            let trace = unsafe { OpenTraceW(&mut logfile) };
            if trace.Value == INVALID_PROCESSTRACE_HANDLE {
                tracing::error!("OpenTraceW failed for ETW session");
                return;
            }
            // SAFETY: trace is the handle OpenTraceW returned; blocks until
            // the session is stopped / trace closed from stop().
            let rc = unsafe { ProcessTrace(&[trace], None, None) };
            if rc != ERROR_SUCCESS {
                tracing::warn!(code = rc.0, "ProcessTrace ended");
            }
            // SAFETY: closing the handle this thread opened.
            unsafe {
                let _ = CloseTrace(trace);
            }
        });
        Ok(Self {
            session_name: session_name.to_string(),
            control_handle: handle,
            thread: Some(thread),
            context,
        })
    }

    /// (EventsLost, BuffersLost+RealTimeBuffersLost) from QueryTraceW.
    pub fn lost_counters(&self) -> CollectorResult<(u64, u64)> {
        let mut props = PropertiesBuffer::new(&self.session_name);
        // SAFETY: props/name outlive the call; handle is our live session.
        let rc = unsafe { QueryTraceW(self.control_handle, props.name_ptr(), props.as_mut_ptr()) };
        if rc != ERROR_SUCCESS {
            return Err(win32_err("QueryTraceW", rc));
        }
        // SAFETY: QueryTraceW filled the properties struct in our buffer.
        let (events, buffers) = unsafe {
            let p = &*props.as_mut_ptr();
            (
                p.EventsLost as u64,
                p.LogBuffersLost as u64 + p.RealTimeBuffersLost as u64,
            )
        };
        Ok((events, buffers))
    }

    pub fn stop(mut self) {
        let mut props = PropertiesBuffer::new(&self.session_name);
        // SAFETY: stopping our own session; this makes ProcessTrace return.
        unsafe {
            let _ = ControlTraceW(
                self.control_handle,
                props.name_ptr(),
                props.as_mut_ptr(),
                EVENT_TRACE_CONTROL_STOP,
            );
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: ProcessTrace has returned (thread joined), so no callback
        // can still reference the context box.
        unsafe {
            drop(Box::from_raw(self.context));
        }
    }
}
