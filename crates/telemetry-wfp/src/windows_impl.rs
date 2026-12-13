//! Windows WFP engine open + net-event subscription. `unsafe` confined here.
//!
//! Safety invariants: the callback context is a boxed `SharedBuffer` leaked
//! for the subscription lifetime and reclaimed only after
//! `FwpmNetEventUnsubscribe0` returns; the callback copies header fields out
//! of `FWPM_NET_EVENT1` and retains no pointers into it.

use super::*;
use std::ffi::c_void;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FwpmEngineClose0, FwpmEngineOpen0, FwpmNetEventSubscribe0, FwpmNetEventUnsubscribe0,
    FWPM_NET_EVENT1, FWPM_NET_EVENT_SUBSCRIPTION0, FWP_IP_VERSION_V4, FWP_IP_VERSION_V6,
};
use windows::Win32::System::Rpc::RPC_C_AUTHN_DEFAULT;

const FILETIME_EPOCH_OFFSET_TICKS: i64 = 116_444_736_000_000_000;
const TICKS_PER_MS: i64 = 10_000;

fn wfp_err(what: &str, rc: u32) -> CollectorError {
    // ERROR_ACCESS_DENIED (5): opening the WFP engine / subscribing to net
    // events requires administrative rights on most configurations.
    if rc == 5 {
        CollectorError::PermissionDenied(format!(
            "{what}: access denied (WFP observation requires administrative rights)"
        ))
    } else {
        CollectorError::failed(format!("{what} failed with Win32 error {rc}"))
    }
}

fn open_engine() -> CollectorResult<HANDLE> {
    let mut engine = HANDLE::default();
    // SAFETY: null server/auth identity = local engine with default auth;
    // engine is a valid out-pointer.
    let rc = unsafe {
        FwpmEngineOpen0(
            windows::core::PCWSTR::null(),
            RPC_C_AUTHN_DEFAULT as u32,
            None,
            None,
            &mut engine,
        )
    };
    if rc != 0 {
        return Err(wfp_err("FwpmEngineOpen0", rc));
    }
    Ok(engine)
}

pub fn probe_engine() -> CollectorResult<()> {
    let engine = open_engine()?;
    // SAFETY: engine came from the successful open above.
    unsafe {
        let _ = FwpmEngineClose0(engine);
    }
    Ok(())
}

unsafe extern "system" fn net_event_callback(context: *mut c_void, event: *const FWPM_NET_EVENT1) {
    if context.is_null() || event.is_null() {
        return;
    }
    // SAFETY: context is the boxed SharedBuffer leaked in start(); event is
    // valid for the callback duration and only header fields are copied.
    let (buffer, raw) = unsafe {
        let buffer = &*(context as *const SharedBuffer);
        let header = &(*event).header;
        let ticks = ((header.timeStamp.dwHighDateTime as i64) << 32)
            | header.timeStamp.dwLowDateTime as i64;
        let occurred_at = if ticks > FILETIME_EPOCH_OFFSET_TICKS {
            (ticks - FILETIME_EPOCH_OFFSET_TICKS) / TICKS_PER_MS
        } else {
            0
        };
        let (local_addr, remote_addr) = if header.ipVersion == FWP_IP_VERSION_V4 {
            (
                Ipv4Addr::from(header.Anonymous1.localAddrV4.to_be_bytes()).to_string(),
                Ipv4Addr::from(header.Anonymous2.remoteAddrV4.to_be_bytes()).to_string(),
            )
        } else if header.ipVersion == FWP_IP_VERSION_V6 {
            (
                Ipv6Addr::from(header.Anonymous1.localAddrV6.byteArray16).to_string(),
                Ipv6Addr::from(header.Anonymous2.remoteAddrV6.byteArray16).to_string(),
            )
        } else {
            ("unknown".to_string(), "unknown".to_string())
        };
        (
            buffer,
            RawWfpEvent {
                event_type: (*event).r#type.0,
                occurred_at,
                ip_protocol: header.ipProtocol,
                local_addr,
                local_port: header.localPort,
                remote_addr,
                remote_port: header.remotePort,
            },
        )
    };
    if let Ok(mut buf) = buffer.lock() {
        buf.push(raw);
    }
}

pub struct WfpSubscription {
    engine: HANDLE,
    subscription: HANDLE,
    context: *mut SharedBuffer,
}

// Engine/subscription handles are owned exclusively; stop() unsubscribes
// before reclaiming the context.
unsafe impl Send for WfpSubscription {}

impl WfpSubscription {
    pub fn start(buffer: SharedBuffer) -> CollectorResult<Self> {
        let engine = open_engine()?;
        let context = Box::into_raw(Box::new(buffer));
        let subscription_desc = FWPM_NET_EVENT_SUBSCRIPTION0 {
            enumTemplate: std::ptr::null_mut(),
            flags: 0,
            sessionKey: Default::default(),
        };
        let mut subscription = HANDLE::default();
        // SAFETY: engine is live; desc/context outlive the call; the
        // callback context stays valid until stop() unsubscribes.
        let rc = unsafe {
            FwpmNetEventSubscribe0(
                engine,
                &subscription_desc,
                Some(net_event_callback),
                Some(context as *mut c_void),
                &mut subscription,
            )
        };
        if rc != 0 {
            // SAFETY: no subscription was created; reclaim context and close.
            unsafe {
                drop(Box::from_raw(context));
                let _ = FwpmEngineClose0(engine);
            }
            return Err(wfp_err("FwpmNetEventSubscribe0", rc));
        }
        Ok(Self {
            engine,
            subscription,
            context,
        })
    }

    pub fn stop(self) {
        // SAFETY: unsubscribe first so no callback can run afterwards, then
        // close the engine and reclaim the context box.
        unsafe {
            let _ = FwpmNetEventUnsubscribe0(self.engine, self.subscription);
            let _ = FwpmEngineClose0(self.engine);
            drop(Box::from_raw(self.context));
        }
    }
}
