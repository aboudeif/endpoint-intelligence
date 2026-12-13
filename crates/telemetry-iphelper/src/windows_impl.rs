//! Windows IP Helper table reads. `unsafe` is confined here: each table is
//! fetched into an owned byte buffer sized by the API's own probe, then rows
//! are read with unaligned reads bounded by the reported entry count.

use super::*;
use ei_common::Attribution;
use ei_network_intelligence::connection_id;
use std::ffi::c_void;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_TCPTABLE_OWNER_PID, MIB_UDP6TABLE_OWNER_PID, MIB_UDPTABLE_OWNER_PID,
    TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

/// First probe allocation; the API reports the exact size when too small.
const INITIAL_TABLE_BYTES: usize = 16 * 1024;
/// Refuse absurd table sizes rather than allocating unboundedly on a
/// corrupt size report (a full table is far below this on real systems).
const MAX_TABLE_BYTES: usize = 256 * 1024 * 1024;

fn fetch_table(
    mut call: impl FnMut(*mut c_void, &mut u32) -> u32,
    what: &str,
) -> CollectorResult<Vec<u8>> {
    let mut size = INITIAL_TABLE_BYTES as u32;
    loop {
        if size as usize > MAX_TABLE_BYTES {
            return Err(CollectorError::failed(format!(
                "{what}: reported table size {size} exceeds bound"
            )));
        }
        let mut buf = vec![0u8; size as usize];
        let rc = call(buf.as_mut_ptr() as *mut c_void, &mut size);
        if rc == ERROR_SUCCESS.0 {
            buf.truncate(size as usize);
            return Ok(buf);
        }
        if rc == ERROR_INSUFFICIENT_BUFFER.0 {
            continue; // `size` now holds the required length; retry.
        }
        return Err(CollectorError::failed(format!(
            "{what} failed with Win32 error {rc}"
        )));
    }
}

/// Read `count` rows of `T` starting at byte `offset`, bounded by the buffer.
fn rows<T: Copy>(buf: &[u8], offset: usize, count: usize) -> Vec<T> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let start = offset + i * std::mem::size_of::<T>();
        if start + std::mem::size_of::<T>() > buf.len() {
            break; // truncated table: report what was actually read
        }
        // SAFETY: bounds checked above; unaligned read because the table
        // buffer is a byte vector with no alignment guarantee for T.
        out.push(unsafe { std::ptr::read_unaligned(buf.as_ptr().add(start) as *const T) });
    }
    out
}

fn entry_count(buf: &[u8]) -> usize {
    if buf.len() < 4 {
        return 0;
    }
    u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize
}

/// Ports in MIB rows are stored in network byte order in the low 16 bits.
fn mib_port(raw: u32) -> u16 {
    u16::from_be(raw as u16)
}

/// IPv4 addresses in MIB rows are the 4 address bytes in order.
fn mib_ipv4(raw: u32) -> String {
    Ipv4Addr::from(raw.to_le_bytes()).to_string()
}

fn record(
    protocol: &str,
    local_addr: String,
    local_port: u16,
    remote_addr: Option<String>,
    remote_port: Option<u16>,
    state: String,
    pid: u32,
) -> ConnectionRecord {
    let mut c = ConnectionRecord {
        id: String::new(),
        process_instance_id: None, // resolved by ingestion from pid + start time
        pid: Some(pid),
        protocol: protocol.to_string(),
        local_addr,
        local_port,
        remote_addr,
        remote_port,
        state,
        bytes_sent: 0,
        bytes_received: 0,
        first_seen: 0,
        last_seen: 0,
        attribution: Attribution::Exact,
    };
    c.id = connection_id(&c);
    c
}

fn tcp4() -> CollectorResult<Vec<ConnectionRecord>> {
    let buf = fetch_table(
        |ptr, size| unsafe {
            // SAFETY: ptr/size describe the caller's owned buffer.
            GetExtendedTcpTable(
                Some(ptr),
                size,
                false,
                AF_INET.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        },
        "GetExtendedTcpTable(AF_INET)",
    )?;
    let offset = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
    Ok(
        rows::<MIB_TCPROW_OWNER_PID>(&buf, offset, entry_count(&buf))
            .into_iter()
            .map(|r| {
                record(
                    "tcp",
                    mib_ipv4(r.dwLocalAddr),
                    mib_port(r.dwLocalPort),
                    Some(mib_ipv4(r.dwRemoteAddr)),
                    Some(mib_port(r.dwRemotePort)),
                    tcp_state_name(r.dwState).to_string(),
                    r.dwOwningPid,
                )
            })
            .collect(),
    )
}

fn tcp6() -> CollectorResult<Vec<ConnectionRecord>> {
    let buf = fetch_table(
        |ptr, size| unsafe {
            // SAFETY: ptr/size describe the caller's owned buffer.
            GetExtendedTcpTable(
                Some(ptr),
                size,
                false,
                AF_INET6.0 as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            )
        },
        "GetExtendedTcpTable(AF_INET6)",
    )?;
    let offset = std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table);
    type Row = <MIB_TCP6TABLE_OWNER_PID as TableRow>::Row;
    Ok(rows::<Row>(&buf, offset, entry_count(&buf))
        .into_iter()
        .map(|r| {
            record(
                "tcp",
                Ipv6Addr::from(r.ucLocalAddr).to_string(),
                mib_port(r.dwLocalPort),
                Some(Ipv6Addr::from(r.ucRemoteAddr).to_string()),
                Some(mib_port(r.dwRemotePort)),
                tcp_state_name(r.dwState).to_string(),
                r.dwOwningPid,
            )
        })
        .collect())
}

fn udp4() -> CollectorResult<Vec<ConnectionRecord>> {
    let buf = fetch_table(
        |ptr, size| unsafe {
            // SAFETY: ptr/size describe the caller's owned buffer.
            GetExtendedUdpTable(
                Some(ptr),
                size,
                false,
                AF_INET.0 as u32,
                UDP_TABLE_OWNER_PID,
                0,
            )
        },
        "GetExtendedUdpTable(AF_INET)",
    )?;
    let offset = std::mem::offset_of!(MIB_UDPTABLE_OWNER_PID, table);
    type Row = <MIB_UDPTABLE_OWNER_PID as TableRow>::Row;
    Ok(rows::<Row>(&buf, offset, entry_count(&buf))
        .into_iter()
        .map(|r| {
            record(
                "udp",
                mib_ipv4(r.dwLocalAddr),
                mib_port(r.dwLocalPort),
                None,
                None,
                "bound".to_string(),
                r.dwOwningPid,
            )
        })
        .collect())
}

fn udp6() -> CollectorResult<Vec<ConnectionRecord>> {
    let buf = fetch_table(
        |ptr, size| unsafe {
            // SAFETY: ptr/size describe the caller's owned buffer.
            GetExtendedUdpTable(
                Some(ptr),
                size,
                false,
                AF_INET6.0 as u32,
                UDP_TABLE_OWNER_PID,
                0,
            )
        },
        "GetExtendedUdpTable(AF_INET6)",
    )?;
    let offset = std::mem::offset_of!(MIB_UDP6TABLE_OWNER_PID, table);
    type Row = <MIB_UDP6TABLE_OWNER_PID as TableRow>::Row;
    Ok(rows::<Row>(&buf, offset, entry_count(&buf))
        .into_iter()
        .map(|r| {
            record(
                "udp",
                Ipv6Addr::from(r.ucLocalAddr).to_string(),
                mib_port(r.dwLocalPort),
                None,
                None,
                "bound".to_string(),
                r.dwOwningPid,
            )
        })
        .collect())
}

/// Associates each MIB table type with its row type without naming the
/// generated row structs at every call site.
trait TableRow {
    type Row: Copy;
}
impl TableRow for MIB_TCP6TABLE_OWNER_PID {
    type Row = windows::Win32::NetworkManagement::IpHelper::MIB_TCP6ROW_OWNER_PID;
}
impl TableRow for MIB_UDPTABLE_OWNER_PID {
    type Row = windows::Win32::NetworkManagement::IpHelper::MIB_UDPROW_OWNER_PID;
}
impl TableRow for MIB_UDP6TABLE_OWNER_PID {
    type Row = windows::Win32::NetworkManagement::IpHelper::MIB_UDP6ROW_OWNER_PID;
}

pub fn snapshot_connections() -> CollectorResult<Vec<ConnectionRecord>> {
    let mut out = Vec::new();
    // A failure in one family (e.g. IPv6 disabled) must not hide the others;
    // surface the first error only if nothing could be read at all.
    let mut first_error: Option<CollectorError> = None;
    for result in [tcp4(), tcp6(), udp4(), udp6()] {
        match result {
            Ok(mut rows) => out.append(&mut rows),
            Err(e) => {
                tracing::warn!(error = %e, "IP Helper table read failed");
                if first_error.is_none() {
                    first_error = Some(e);
                }
            }
        }
    }
    if out.is_empty() {
        if let Some(e) = first_error {
            return Err(e);
        }
    }
    Ok(out)
}
