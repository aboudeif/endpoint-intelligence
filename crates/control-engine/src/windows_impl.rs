//! Windows WFP filter creation/removal and process termination.
//! `unsafe` is confined here. This code only runs after the control
//! engine's configuration + approval gates have passed.
//!
//! GUIDs are the documented fwpmu.h identifiers:
//! - FWPM_LAYER_ALE_AUTH_CONNECT_V4 {c38d57d1-05a7-4c33-904f-7fbceee60e82}
//! - FWPM_LAYER_ALE_AUTH_CONNECT_V6 {4a72393b-319f-44bc-84c3-ba54dcb3b6b4}
//! - FWPM_CONDITION_ALE_APP_ID     {d78e1e87-8644-4ea5-9437-d809ecefc971}
//! - FWPM_CONDITION_IP_REMOTE_ADDRESS {b235ae9a-1d64-49b8-a44c-5ff3d9095045}
//! - FWPM_CONDITION_IP_REMOTE_PORT {c35a604d-d22b-4e1a-91b4-68f674ee674b}
//! - FWPM_CONDITION_IP_PROTOCOL    {3971ef2b-623e-4f9a-8cb1-6e79b806b9a7}
//!
//! Filters live in our own sublayer so they are identifiable and removable
//! as a group; rollback deletes by the exact filter ids returned here.

use super::*;
use std::ffi::c_void;
use std::net::IpAddr;
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FwpmEngineClose0, FwpmEngineOpen0, FwpmFilterAdd0, FwpmFilterDeleteById0, FwpmFreeMemory0,
    FwpmGetAppIdFromFileName0, FwpmSubLayerAdd0, FWPM_DISPLAY_DATA0, FWPM_FILTER0,
    FWPM_FILTER_CONDITION0, FWPM_SUBLAYER0, FWP_ACTION_BLOCK, FWP_ACTION_PERMIT, FWP_BYTE_BLOB,
    FWP_BYTE_BLOB_TYPE, FWP_EMPTY, FWP_MATCH_EQUAL, FWP_UINT16, FWP_UINT8, FWP_V4_ADDR_AND_MASK,
    FWP_V4_ADDR_MASK, FWP_V6_ADDR_AND_MASK, FWP_V6_ADDR_MASK,
};
use windows::Win32::System::Rpc::RPC_C_AUTHN_DEFAULT;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

/// Our WFP sublayer. A product-owned GUID (not a Microsoft identifier).
const SUBLAYER_KEY: GUID = GUID::from_values(
    0x7e1a_4c2d,
    0x9b3f,
    0x4a6e,
    [0x8d, 0x21, 0x45, 0x49, 0x43, 0x54, 0x52, 0x4c],
);
/// Sublayer weight: above the universal sublayer's typical range so an
/// explicitly approved block is evaluated before generic permits, below
/// IPsec tunnel sublayers. Provisional pending on-device verification.
const SUBLAYER_WEIGHT: u16 = 0x8000;
/// FWP_E_ALREADY_EXISTS: sublayer already registered by a previous run.
const FWP_E_ALREADY_EXISTS: u32 = 0x8032_0009;

fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> GUID {
    GUID::from_values(d1, d2, d3, d4)
}
fn layer_v4() -> GUID {
    guid(
        0xc38d_57d1,
        0x05a7,
        0x4c33,
        [0x90, 0x4f, 0x7f, 0xbc, 0xee, 0xe6, 0x0e, 0x82],
    )
}
fn layer_v6() -> GUID {
    guid(
        0x4a72_393b,
        0x319f,
        0x44bc,
        [0x84, 0xc3, 0xba, 0x54, 0xdc, 0xb3, 0xb6, 0xb4],
    )
}
fn condition_app_id() -> GUID {
    guid(
        0xd78e_1e87,
        0x8644,
        0x4ea5,
        [0x94, 0x37, 0xd8, 0x09, 0xec, 0xef, 0xc9, 0x71],
    )
}
fn condition_remote_address() -> GUID {
    guid(
        0xb235_ae9a,
        0x1d64,
        0x49b8,
        [0xa4, 0x4c, 0x5f, 0xf3, 0xd9, 0x09, 0x50, 0x45],
    )
}
fn condition_remote_port() -> GUID {
    guid(
        0xc35a_604d,
        0xd22b,
        0x4e1a,
        [0x91, 0xb4, 0x68, 0xf6, 0x74, 0xee, 0x67, 0x4b],
    )
}
fn condition_ip_protocol() -> GUID {
    guid(
        0x3971_ef2b,
        0x623e,
        0x4f9a,
        [0x8c, 0xb1, 0x6e, 0x79, 0xb8, 0x06, 0xb9, 0xa7],
    )
}

fn wfp_err(what: &str, rc: u32) -> ControlError {
    if rc == 5 {
        ControlError::Approval(format!(
            "{what}: access denied (WFP control requires administrative rights)"
        ))
    } else {
        ControlError::Failed(format!("{what} failed with Win32/WFP error 0x{rc:08x}"))
    }
}

struct Engine(HANDLE);
impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: engine came from FwpmEngineOpen0 and is closed once.
        unsafe {
            let _ = FwpmEngineClose0(self.0);
        }
    }
}

fn open_engine() -> ControlResult<Engine> {
    let mut engine = HANDLE::default();
    // SAFETY: null server = local engine; engine is a valid out-pointer.
    let rc = unsafe {
        FwpmEngineOpen0(
            PCWSTR::null(),
            RPC_C_AUTHN_DEFAULT as u32,
            None,
            None,
            &mut engine,
        )
    };
    if rc != 0 {
        return Err(wfp_err("FwpmEngineOpen0", rc));
    }
    Ok(Engine(engine))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn ensure_sublayer(engine: &Engine) -> ControlResult<()> {
    let mut name = wide("Endpoint Intelligence control");
    let sublayer = FWPM_SUBLAYER0 {
        subLayerKey: SUBLAYER_KEY,
        displayData: FWPM_DISPLAY_DATA0 {
            name: PWSTR(name.as_mut_ptr()),
            description: PWSTR::null(),
        },
        flags: 0,
        providerKey: std::ptr::null_mut(),
        providerData: FWP_BYTE_BLOB {
            size: 0,
            data: std::ptr::null_mut(),
        },
        weight: SUBLAYER_WEIGHT,
    };
    // SAFETY: sublayer/name outlive the call; engine is live.
    let rc = unsafe { FwpmSubLayerAdd0(engine.0, &sublayer, None) };
    if rc == 0 || rc == FWP_E_ALREADY_EXISTS {
        Ok(())
    } else {
        Err(wfp_err("FwpmSubLayerAdd0", rc))
    }
}

/// Owns the condition values whose pointers live inside FWPM_FILTER_CONDITION0.
struct ConditionSet {
    conditions: Vec<FWPM_FILTER_CONDITION0>,
    v4_mask: Option<Box<FWP_V4_ADDR_AND_MASK>>,
    v6_mask: Option<Box<FWP_V6_ADDR_AND_MASK>>,
    app_blob: *mut FWP_BYTE_BLOB,
}

impl Drop for ConditionSet {
    fn drop(&mut self) {
        if !self.app_blob.is_null() {
            // SAFETY: app_blob came from FwpmGetAppIdFromFileName0 and is
            // freed with the documented FwpmFreeMemory0 exactly once.
            unsafe {
                FwpmFreeMemory0(&mut (self.app_blob as *mut c_void));
            }
        }
    }
}

fn build_conditions(policy: &Policy, layer_is_v6: bool) -> ControlResult<ConditionSet> {
    let mut set = ConditionSet {
        conditions: Vec::new(),
        v4_mask: None,
        v6_mask: None,
        app_blob: std::ptr::null_mut(),
    };
    if let Some(path) = &policy.process_path {
        let wide_path = wide(path);
        let mut blob: *mut FWP_BYTE_BLOB = std::ptr::null_mut();
        // SAFETY: wide_path is NUL-terminated; blob is a valid out-pointer.
        let rc = unsafe { FwpmGetAppIdFromFileName0(PCWSTR(wide_path.as_ptr()), &mut blob) };
        if rc != 0 {
            return Err(wfp_err("FwpmGetAppIdFromFileName0", rc));
        }
        set.app_blob = blob;
        let mut condition = FWPM_FILTER_CONDITION0 {
            fieldKey: condition_app_id(),
            matchType: FWP_MATCH_EQUAL,
            ..Default::default()
        };
        condition.conditionValue.r#type = FWP_BYTE_BLOB_TYPE;
        condition.conditionValue.Anonymous.byteBlob = blob;
        set.conditions.push(condition);
    }
    if let Some(addr_text) = &policy.remote_addr {
        let addr: IpAddr = addr_text
            .parse()
            .map_err(|_| ControlError::Invalid(format!("bad remote_addr {addr_text:?}")))?;
        let mut condition = FWPM_FILTER_CONDITION0 {
            fieldKey: condition_remote_address(),
            matchType: FWP_MATCH_EQUAL,
            ..Default::default()
        };
        match (addr, layer_is_v6) {
            (IpAddr::V4(v4), false) => {
                // FWP_V4_ADDR_AND_MASK.addr is host byte order.
                set.v4_mask = Some(Box::new(FWP_V4_ADDR_AND_MASK {
                    addr: u32::from(v4),
                    mask: u32::MAX,
                }));
                condition.conditionValue.r#type = FWP_V4_ADDR_MASK;
                condition.conditionValue.Anonymous.v4AddrMask =
                    set.v4_mask.as_mut().unwrap().as_mut() as *mut _;
            }
            (IpAddr::V6(v6), true) => {
                set.v6_mask = Some(Box::new(FWP_V6_ADDR_AND_MASK {
                    addr: v6.octets(),
                    prefixLength: 128,
                }));
                condition.conditionValue.r#type = FWP_V6_ADDR_MASK;
                condition.conditionValue.Anonymous.v6AddrMask =
                    set.v6_mask.as_mut().unwrap().as_mut() as *mut _;
            }
            _ => {
                return Err(ControlError::Invalid(
                    "remote_addr family does not match filter layer".into(),
                ))
            }
        }
        set.conditions.push(condition);
    }
    if let Some(port) = policy.remote_port {
        let mut condition = FWPM_FILTER_CONDITION0 {
            fieldKey: condition_remote_port(),
            matchType: FWP_MATCH_EQUAL,
            ..Default::default()
        };
        condition.conditionValue.r#type = FWP_UINT16;
        condition.conditionValue.Anonymous.uint16 = port;
        set.conditions.push(condition);
    }
    if let Some(proto) = policy.protocol_number() {
        let mut condition = FWPM_FILTER_CONDITION0 {
            fieldKey: condition_ip_protocol(),
            matchType: FWP_MATCH_EQUAL,
            ..Default::default()
        };
        condition.conditionValue.r#type = FWP_UINT8;
        condition.conditionValue.Anonymous.uint8 = proto;
        set.conditions.push(condition);
    }
    Ok(set)
}

pub fn apply_policy_filters(policy: &Policy) -> ControlResult<Vec<u64>> {
    let engine = open_engine()?;
    ensure_sublayer(&engine)?;
    // Address-scoped policies filter only their family; app/port-scoped
    // policies must cover both families or IPv6 would bypass them.
    let layers: Vec<(GUID, bool)> = match policy
        .remote_addr
        .as_deref()
        .and_then(|a| a.parse::<IpAddr>().ok())
    {
        Some(IpAddr::V4(_)) => vec![(layer_v4(), false)],
        Some(IpAddr::V6(_)) => vec![(layer_v6(), true)],
        _ => vec![(layer_v4(), false), (layer_v6(), true)],
    };
    let mut filter_ids = Vec::new();
    for (layer_key, is_v6) in layers {
        let mut conditions = build_conditions(policy, is_v6)?;
        let mut name = wide(&format!("EndpointIntelligence: {}", policy.name));
        let mut filter = FWPM_FILTER0 {
            displayData: FWPM_DISPLAY_DATA0 {
                name: PWSTR(name.as_mut_ptr()),
                description: PWSTR::null(),
            },
            layerKey: layer_key,
            subLayerKey: SUBLAYER_KEY,
            numFilterConditions: conditions.conditions.len() as u32,
            filterCondition: conditions.conditions.as_mut_ptr(),
            ..Default::default()
        };
        // Auto-weight: let WFP assign weight within our sublayer.
        filter.weight.r#type = FWP_EMPTY;
        filter.action.r#type = match policy.action {
            PolicyAction::Block => FWP_ACTION_BLOCK,
            PolicyAction::Allow => FWP_ACTION_PERMIT,
        };
        let mut filter_id: u64 = 0;
        // SAFETY: filter/conditions/name outlive the call; engine is live;
        // filter_id is a valid out-pointer.
        let rc = unsafe { FwpmFilterAdd0(engine.0, &filter, None, Some(&mut filter_id)) };
        if rc != 0 {
            // Roll back any filters already added for this policy so a
            // half-applied policy never persists.
            let _ = remove_filters(&filter_ids);
            return Err(wfp_err("FwpmFilterAdd0", rc));
        }
        filter_ids.push(filter_id);
    }
    Ok(filter_ids)
}

pub fn remove_filters(filter_ids: &[u64]) -> ControlResult<()> {
    if filter_ids.is_empty() {
        return Ok(());
    }
    let engine = open_engine()?;
    let mut first_error = None;
    for id in filter_ids {
        // SAFETY: engine is live; deleting by the id FwpmFilterAdd0 gave us.
        let rc = unsafe { FwpmFilterDeleteById0(engine.0, *id) };
        if rc != 0 && first_error.is_none() {
            first_error = Some(wfp_err("FwpmFilterDeleteById0", rc));
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

pub fn terminate_process(pid: u32) -> ControlResult<()> {
    // SAFETY: no pointers; returns an owned handle or an error.
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }
        .map_err(|e| ControlError::Failed(format!("OpenProcess({pid}): {e}")))?;
    // SAFETY: handle is live; exit code is our named constant.
    let result = unsafe { TerminateProcess(handle, TERMINATE_EXIT_CODE) };
    // SAFETY: closing the handle OpenProcess returned, exactly once.
    unsafe {
        let _ = CloseHandle(handle);
    }
    result.map_err(|e| ControlError::Failed(format!("TerminateProcess({pid}): {e}")))
}
