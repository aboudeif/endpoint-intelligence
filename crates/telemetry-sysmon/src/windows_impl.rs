//! Windows wevtapi reads of the Sysmon operational channel. Read-only:
//! this module only queries and renders events; it never writes to the log
//! or touches Sysmon configuration. `unsafe` is confined here; every
//! EVT_HANDLE is closed exactly once.

use super::*;
use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows::Win32::System::EventLog::{
    EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender,
    EvtRenderEventXml, EVT_HANDLE,
};

/// Initial XML render buffer (chars); grown to the API-reported size.
const INITIAL_RENDER_CHARS: usize = 8192;
/// EvtNext timeout: return immediately with what is available.
const EVT_NEXT_TIMEOUT_MS: u32 = 0;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn query_events(query: &str, max: usize) -> CollectorResult<Vec<String>> {
    let channel = wide(SYSMON_CHANNEL);
    let query_wide = wide(query);
    // SAFETY: channel/query are NUL-terminated and outlive the call; a null
    // session means the local machine. Failure here usually means Sysmon is
    // not installed (channel absent) — reported as Unavailable.
    let result_set = unsafe {
        EvtQuery(
            None,
            PCWSTR(channel.as_ptr()),
            PCWSTR(query_wide.as_ptr()),
            EvtQueryChannelPath.0,
        )
    }
    .map_err(|e| {
        CollectorError::unavailable(format!(
            "Sysmon channel {SYSMON_CHANNEL} not queryable (Sysmon absent?): {e}"
        ))
    })?;
    let documents = read_result_set(result_set, max);
    // SAFETY: result_set came from the successful EvtQuery above.
    unsafe {
        let _ = EvtClose(result_set);
    }
    documents
}

fn read_result_set(result_set: EVT_HANDLE, max: usize) -> CollectorResult<Vec<String>> {
    let mut documents = Vec::new();
    while documents.len() < max {
        let batch = (max - documents.len()).min(MAX_EVENTS_PER_POLL);
        let mut handles = vec![0isize; batch];
        let mut returned = 0u32;
        // SAFETY: handles slice and returned out-pointer are valid; each
        // returned handle is closed below after rendering.
        let ok = unsafe {
            EvtNext(
                result_set,
                &mut handles,
                EVT_NEXT_TIMEOUT_MS,
                0,
                &mut returned,
            )
        };
        if let Err(e) = ok {
            if e.code() == ERROR_NO_MORE_ITEMS.to_hresult() {
                break;
            }
            return Err(CollectorError::failed(format!("EvtNext: {e}")));
        }
        if returned == 0 {
            break;
        }
        for handle in handles.into_iter().take(returned as usize).map(EVT_HANDLE) {
            match render_xml(handle) {
                Ok(xml) => documents.push(xml),
                Err(e) => tracing::warn!(error = %e, "Sysmon event render failed; skipping"),
            }
            // SAFETY: handle came from EvtNext and is closed exactly once.
            unsafe {
                let _ = EvtClose(handle);
            }
        }
    }
    Ok(documents)
}

fn render_xml(event: EVT_HANDLE) -> CollectorResult<String> {
    let mut buf = vec![0u16; INITIAL_RENDER_CHARS];
    let mut used = 0u32;
    let mut properties = 0u32;
    // SAFETY: buf/used/properties describe the same allocation; on
    // ERROR_INSUFFICIENT_BUFFER `used` reports the required byte count.
    let first = unsafe {
        EvtRender(
            None,
            event,
            EvtRenderEventXml.0,
            (buf.len() * 2) as u32,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            &mut used,
            &mut properties,
        )
    };
    if first.is_err() {
        if used == 0 {
            return Err(CollectorError::failed("EvtRender failed with no size hint"));
        }
        buf = vec![0u16; (used as usize).div_ceil(2)];
        // SAFETY: buf now has the API-reported size.
        unsafe {
            EvtRender(
                None,
                event,
                EvtRenderEventXml.0,
                (buf.len() * 2) as u32,
                Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
                &mut used,
                &mut properties,
            )
        }
        .map_err(|e| CollectorError::failed(format!("EvtRender: {e}")))?;
    }
    let chars = (used as usize / 2).min(buf.len());
    let end = buf[..chars].iter().position(|&c| c == 0).unwrap_or(chars);
    Ok(String::from_utf16_lossy(&buf[..end]))
}

/// Fetch events newer than `cursor`. With no cursor, returns
/// `baseline_only=true` plus the newest record id, so first contact does not
/// replay the entire log as current activity.
pub fn fetch_new_events(
    cursor: Option<u64>,
    max: usize,
) -> CollectorResult<(Vec<String>, Option<u64>, bool)> {
    match cursor {
        None => {
            // Newest single event, reverse direction.
            let channel = wide(SYSMON_CHANNEL);
            let query = wide("*");
            // SAFETY: as in query_events; reverse flag added.
            let result_set = unsafe {
                EvtQuery(
                    None,
                    PCWSTR(channel.as_ptr()),
                    PCWSTR(query.as_ptr()),
                    EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
                )
            }
            .map_err(|e| {
                CollectorError::unavailable(format!(
                    "Sysmon channel {SYSMON_CHANNEL} not queryable (Sysmon absent?): {e}"
                ))
            })?;
            let docs = read_result_set(result_set, 1);
            // SAFETY: closing the handle EvtQuery returned.
            unsafe {
                let _ = EvtClose(result_set);
            }
            let docs = docs?;
            let latest = docs
                .first()
                .and_then(|xml| parse_sysmon_xml(xml))
                .and_then(|ev| ev.record_id);
            Ok((Vec::new(), latest, true))
        }
        Some(cursor) => {
            // XPath over the System section; record ids are monotonic.
            let query = format!("*[System[(EventRecordID > {cursor})]]");
            let docs = query_events(&query, max)?;
            Ok((docs, Some(cursor), false))
        }
    }
}
