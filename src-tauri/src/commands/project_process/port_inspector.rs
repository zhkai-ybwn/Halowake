use std::collections::HashMap;
#[cfg(not(windows))]
use std::process::Command;
use serde::{Deserialize, Serialize};

#[cfg(windows)]
use super::process_runtime::{decode_process_output, silent_command};
use super::process_runtime::{stop_process_by_id, ProjectProcessState};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortProcessInfo {
    pub pid: u32,
    pub instance_id: Option<String>,
    pub name: String,
    pub path: Option<String>,
    pub protocol: String,
    pub local_address: String,
    pub state: String,
    pub is_devdock_managed: bool,
    pub managed_process_id: Option<String>,
    pub project_name: Option<String>,
    pub command_name: Option<String>,
}

#[derive(Debug, Clone)]
struct RawPortRecord {
    pid: u32,
    protocol: String,
    local_address: String,
    state: String,
}

pub fn parse_port_from_addr(addr: &str) -> Option<u16> {
    let colon_pos = addr.rfind(':')?;
    addr[colon_pos + 1..].parse::<u16>().ok()
}

#[cfg(windows)]
fn query_platform_port_records(target_port: u16) -> Result<Vec<RawPortRecord>, String> {
    let output = silent_command("netstat")
        .args(["-ano"])
        .output()
        .map_err(|e| format!("执行 netstat 命令失败: {e}"))?;

    parse_netstat(
        target_port,
        output.status.code(),
        &decode_process_output(&output.stdout),
        &decode_process_output(&output.stderr),
    )
}

const INCOMPLETE: &str = "端口查询结果不完整，请检查工具及权限后重新查询。";

#[cfg(any(windows, test))]
fn parse_netstat(
    target_port: u16,
    status: Option<i32>,
    text: &str,
    err: &str,
) -> Result<Vec<RawPortRecord>, String> {
    if status != Some(0) || !err.trim().is_empty() {
        return Err(format!("netstat 查询失败或权限不足。{}", err.trim()));
    }
    let mut records = Vec::new();
    let mut header_or_data = false;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.last() == Some(&"PID") && fields.len() >= 4 {
            header_or_data = true;
            continue;
        }
        let protocol = fields[0].to_ascii_uppercase();
        let state = match protocol.as_str() {
            "TCP" if fields.len() == 5 => fields[3].to_ascii_uppercase(),
            "UDP" if fields.len() == 4 => "LISTENING".into(),
            "TCP" | "UDP" => return Err(INCOMPLETE.into()),
            _ if !header_or_data => continue, // Localized banner before the column headings.
            _ => return Err(INCOMPLETE.into()),
        };
        header_or_data = true;
        let pid = fields.last().and_then(|s| s.parse().ok()).ok_or(INCOMPLETE)?;
        if parse_port_from_addr(fields[1]).ok_or(INCOMPLETE)? == target_port {
            records.push(RawPortRecord { pid, protocol, local_address: fields[1].into(), state });
        }
    }
    if !header_or_data {
        return Err(INCOMPLETE.into());
    }
    Ok(records)
}

#[cfg(not(windows))]
fn query_platform_port_records(target_port: u16) -> Result<Vec<RawPortRecord>, String> {
    let out = Command::new("lsof")
        .args(["-n", "-P", "-i", &format!(":{target_port}"), "-FpfPnT"])
        .output()
        .map_err(|e| format!("无法执行 lsof，请检查工具及权限。{e}"))?;
    parse_lsof(
        target_port,
        out.status.code(),
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    )
}

#[cfg(any(not(windows), test))]
fn parse_lsof(
    target_port: u16,
    status: Option<i32>,
    text: &str,
    err: &str,
) -> Result<Vec<RawPortRecord>, String> {
    if status == Some(1) && text.trim().is_empty() && err.trim().is_empty() {
        return Ok(Vec::new());
    }
    if status != Some(0) || !err.trim().is_empty() {
        return Err(format!("lsof 查询异常、权限不足或结果不完整。{}", err.trim()));
    }

    // The -F stream groups fields by process and descriptor. -i also matches
    // remote peers, so only compare the first endpoint of each socket.
    let mut records = Vec::new();
    let mut pid = None;
    let mut socket: Option<RawPortRecord> = None;
    let mut complete = false;
    for field in text.lines().filter(|s| !s.is_empty()).chain([""]) {
        if field.starts_with(['p', 'f']) || field.is_empty() {
            if let Some(mut row) = socket.take() {
                let local_port = parse_port_from_addr(&row.local_address).ok_or(INCOMPLETE)?;
                match row.protocol.as_str() {
                    "TCP" => (),
                    "UDP" => row.state = "LISTENING".into(),
                    _ => return Err(INCOMPLETE.into()),
                }
                complete = true;
                if local_port == target_port {
                    records.push(row);
                }
            }
            if let Some(id) = field.strip_prefix('p') {
                if pid.is_some() && !complete {
                    return Err(INCOMPLETE.into());
                }
                pid = Some(id.parse::<u32>().map_err(|_| INCOMPLETE)?);
                complete = false;
            } else if field.starts_with('f') {
                socket = Some(RawPortRecord {
                    pid: pid.ok_or(INCOMPLETE)?,
                    protocol: String::new(),
                    local_address: String::new(),
                    state: "UNKNOWN".into(),
                });
            }
            continue;
        }
        let row = socket.as_mut().ok_or(INCOMPLETE)?;
        if let Some(protocol) = field.strip_prefix('P') {
            row.protocol = protocol.to_ascii_uppercase();
        } else if let Some(name) = field.strip_prefix('n') {
            row.local_address = name.split("->").next().unwrap_or_default().to_string();
        } else if let Some(state) = field.strip_prefix("TST=") {
            row.state = if state == "LISTEN" { "LISTENING" } else { state }.into();
        } else if !field.starts_with('T') {
            return Err(INCOMPLETE.into());
        }
    }
    if !complete {
        return Err(INCOMPLETE.into());
    }
    Ok(records)
}

const TARGET_CHANGED: &str = "TARGET_CHANGED: 端口归属或进程实例已变化，或身份无法核实。请重新查询。";

fn protected(pid: u32) -> bool {
    matches!(pid, 0 | 1 | 4) || pid == std::process::id() || pid > i32::MAX as u32
}

#[cfg(windows)]
mod windows {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
        fn QueryFullProcessImageNameW(handle: RawHandle, flags: u32, path: *mut u16, size: *mut u32) -> i32;
        fn GetProcessTimes(
            handle: RawHandle,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn TerminateProcess(handle: RawHandle, code: u32) -> i32;
        fn WaitForSingleObject(handle: RawHandle, timeout: u32) -> u32;
    }

    fn open(pid: u32, extra_access: u32) -> Option<OwnedHandle> {
        const QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        let raw = unsafe { OpenProcess(QUERY_LIMITED_INFORMATION | extra_access, 0, pid) };
        if raw.is_null() { None } else { Some(unsafe { OwnedHandle::from_raw_handle(raw) }) }
    }

    fn creation_time(handle: &OwnedHandle) -> Option<String> {
        let mut created = FileTime::default();
        let ok = unsafe {
            GetProcessTimes(
                handle.as_raw_handle(),
                &mut created,
                &mut FileTime::default(),
                &mut FileTime::default(),
                &mut FileTime::default(),
            )
        };
        (ok != 0 && (created.high != 0 || created.low != 0))
            .then(|| format!("{:08x}{:08x}", created.high, created.low))
    }

    pub(super) fn process_instance(pid: u32) -> Option<String> {
        creation_time(&open(pid, 0)?)
    }

    pub(super) fn get_process_details(pid: u32) -> (String, Option<String>) {
        if pid == 0 || pid == 4 {
            return ("System".to_string(), None);
        }
        if let Some(handle) = open(pid, 0) {
            let mut buffer = [0u16; 1024];
            let mut size = buffer.len() as u32;
            let ok = unsafe { QueryFullProcessImageNameW(handle.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut size) };
            if ok != 0 && size > 0 {
                let full_path = String::from_utf16_lossy(&buffer[..size as usize]);
                let name = std::path::Path::new(&full_path)
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| full_path.clone());
                return (name, Some(full_path));
            }
        }
        (format!("PID {pid}"), None)
    }

    pub(super) fn stop_external(pid: u32, expected: &str) -> Result<bool, String> {
        const TERMINATE: u32 = 1;
        const SYNCHRONIZE: u32 = 0x100000;
        // Verify and act on the same process handle, never reopen by numeric PID.
        let handle = open(pid, TERMINATE | SYNCHRONIZE).ok_or(super::TARGET_CHANGED)?;
        if creation_time(&handle).as_deref() != Some(expected)
            || unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } != 258
        {
            return Err(super::TARGET_CHANGED.into());
        }
        if unsafe { TerminateProcess(handle.as_raw_handle(), 1) } == 0 {
            return Err(format!("停止进程失败。{}", std::io::Error::last_os_error()));
        }
        Ok(unsafe { WaitForSingleObject(handle.as_raw_handle(), 1000) } == 0)
    }
}

#[cfg(windows)]
use windows::{get_process_details, process_instance, stop_external};

#[cfg(any(target_os = "linux", test))]
fn linux_start_time(stat: &str) -> Option<String> {
    // Field 2 (comm) can contain spaces and parentheses. Field 22 is starttime.
    let (_, fields) = stat.rsplit_once(')')?;
    let ticks = fields.split_whitespace().nth(19)?.parse::<u64>().ok()?;
    Some(ticks.to_string())
}

#[cfg(target_os = "linux")]
fn process_instance(pid: u32) -> Option<String> {
    linux_start_time(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

#[cfg(target_os = "macos")]
fn process_instance(pid: u32) -> Option<String> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as i32;
    let bytes = unsafe {
        libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size)
    };
    (bytes == size && info.pbi_pid == pid && info.pbi_start_tvsec != 0)
        .then(|| format!("{}:{}", info.pbi_start_tvsec, info.pbi_start_tvusec))
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn process_instance(_pid: u32) -> Option<String> {
    None
}

#[cfg(not(windows))]
fn stop_external(pid: u32, expected: &str) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    let fd = {
        use std::os::fd::{FromRawFd, OwnedFd};
        let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0u32) };
        if raw < 0 {
            return Err(format!("无法锁定进程实例。{}", std::io::Error::last_os_error()));
        }
        unsafe { OwnedFd::from_raw_fd(raw as i32) }
    };
    if process_instance(pid).as_deref() != Some(expected) {
        return Err(TARGET_CHANGED.into());
    }
    #[cfg(target_os = "linux")]
    let result = unsafe {
        use std::os::fd::AsRawFd;
        libc::syscall(libc::SYS_pidfd_send_signal, fd.as_raw_fd(), libc::SIGKILL, std::ptr::null::<libc::siginfo_t>(), 0u32)
    };
    #[cfg(not(target_os = "linux"))]
    let result = unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    if result != 0 {
        return Err(format!("停止进程失败。{}", std::io::Error::last_os_error()));
    }
    for _ in 0..20 {
        if !super::process_runtime::pid_is_alive(pid) {
            return Ok(true);
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(false)
}

#[cfg(not(windows))]
fn get_process_details(pid: u32) -> (String, Option<String>) {
    if let Ok(exe) = std::fs::read_link(format!("/proc/{pid}/exe")) {
        let path = exe.to_string_lossy().to_string();
        let name = std::path::Path::new(&path)
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_else(|| path.clone());
        return (name, Some(path));
    }
    if let Ok(output) = Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output() {
        let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !name.is_empty() {
            return (name, None);
        }
    }
    (format!("PID {pid}"), None)
}

pub fn find_processes(target_port: u16, state: &ProjectProcessState) -> Result<Vec<PortProcessInfo>, String> {
    if target_port == 0 {
        return Err("端口必须在 1 到 65535 之间。".into());
    }

    let records = query_platform_port_records(target_port)?;
    if records.is_empty() {
        return Ok(Vec::new());
    }

    // Group records by PID to consolidate multiple sockets for the same process
    let mut grouped: HashMap<u32, Vec<RawPortRecord>> = HashMap::new();
    for record in records {
        grouped.entry(record.pid).or_default().push(record);
    }

    let mut result = Vec::new();
    for (pid, mut rows) in grouped {
        rows.sort_by(|a, b| (&a.protocol, &a.local_address).cmp(&(&b.protocol, &b.local_address)));
        // Prioritize LISTENING state if present
        let primary = rows
            .iter()
            .find(|r| r.state == "LISTENING")
            .unwrap_or(&rows[0]);

        let state_name = primary.state.clone();
        let protocol = primary.protocol.clone();

        // Unique local addresses
        let mut addresses = Vec::new();
        for r in &rows {
            if !addresses.contains(&r.local_address) {
                addresses.push(r.local_address.clone());
            }
        }
        let local_address = addresses.join(", ");

        let instance = if protected(pid) { None } else { process_instance(pid) };
        let (name, path) = get_process_details(pid);
        let managed_meta = state.find_managed_meta_by_pid(pid)?;
        let instance_id = instance.filter(|id| process_instance(pid).as_ref() == Some(id));
        let is_devdock_managed = managed_meta.is_some();
        let (managed_process_id, project_name, command_name) = match managed_meta {
            Some((id, proj, cmd)) => (Some(id), Some(proj), Some(cmd)),
            None => (None, None, None),
        };

        result.push(PortProcessInfo {
            pid,
            instance_id,
            name,
            path,
            protocol,
            local_address,
            state: state_name,
            is_devdock_managed,
            managed_process_id,
            project_name,
            command_name,
        });
    }

    // Sort: DevDock managed first, then LISTENING first, then by PID
    result.sort_by(|a, b| {
        b.is_devdock_managed
            .cmp(&a.is_devdock_managed)
            .then_with(|| (b.state == "LISTENING").cmp(&(a.state == "LISTENING")))
            .then_with(|| a.pid.cmp(&b.pid))
    });

    Ok(result)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortTarget {
    pub port: u16,
    pub pid: u32,
    pub instance_id: String,
    pub managed_process_id: Option<String>,
    pub protocol: String,
    pub local_address: String,
}

fn stop_checked(
    target: &PortTarget,
    query: impl FnOnce(u16) -> Result<Vec<PortProcessInfo>, String>,
    stop: impl FnOnce(&PortProcessInfo) -> Result<bool, String>,
) -> Result<bool, String> {
    if protected(target.pid) || target.port == 0 || target.instance_id.is_empty() {
        return Err(TARGET_CHANGED.into());
    }
    let rows = query(target.port)?;
    let row = rows.iter().find(|row| {
        row.pid == target.pid
            && row.instance_id.as_ref() == Some(&target.instance_id)
            && row.protocol == target.protocol
            && row.local_address == target.local_address
            && row.managed_process_id == target.managed_process_id
            && row.is_devdock_managed == target.managed_process_id.is_some()
    }).ok_or(TARGET_CHANGED)?;
    stop(row)
}

pub fn kill_process(target: PortTarget, state: &ProjectProcessState) -> Result<bool, String> {
    stop_checked(
        &target,
        |port| find_processes(port, state).map_err(|e| format!("TARGET_CHANGED: {e}")),
        |row| {
            if let Some(id) = &row.managed_process_id {
                if process_instance(row.pid).as_ref() != Some(&target.instance_id) {
                    return Err(TARGET_CHANGED.into());
                }
                return stop_process_by_id(state, id).map(|_| true);
            }
            stop_external(row.pid, &target.instance_id)
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn test_parse_port_from_addr() {
        assert_eq!(parse_port_from_addr("0.0.0.0:8080"), Some(8080));
        assert_eq!(parse_port_from_addr("127.0.0.1:3000"), Some(3000));
        assert_eq!(parse_port_from_addr("[::]:5173"), Some(5173));
        assert_eq!(parse_port_from_addr("[::1]:4200"), Some(4200));
        assert_eq!(parse_port_from_addr("*:9000"), Some(9000));
        assert_eq!(parse_port_from_addr("invalid"), None);
    }

    #[test]
    fn scan_rejects_invalid_ports_missing_tools_diagnostics_and_partial_output() {
        assert!(find_processes(0, &ProjectProcessState::default()).is_err());
        assert!(parse_netstat(3000, Some(1), "", "failed").is_err());
        assert!(parse_netstat(3000, Some(0), "unknown format", "").is_err());
        assert!(parse_netstat(3000, Some(0), "TCP 127.0.0.1:3000 *:* LISTENING", "").is_err());
        assert!(parse_netstat(3000, Some(0), "UDP 0.0.0.0:3000 *:* 123", "partial").is_err());
        assert!(parse_lsof(3000, Some(1), "", "").unwrap().is_empty());
        assert!(parse_lsof(3000, Some(1), "", "Permission denied").is_err());
        assert!(parse_lsof(3000, Some(127), "", "").is_err());
        assert!(parse_lsof(3000, None, "", "").is_err());
        assert!(parse_lsof(3000, Some(0), "p12\nf1\nPTCP\nn*:3000", "warning").is_err());
        assert!(parse_lsof(3000, Some(1), "p12\nf1\nPTCP\nn*:3000", "").is_err());
        assert!(parse_lsof(3000, Some(0), "p12\nf1\nPTCP\n", "").is_err());
        assert!(parse_lsof(3000, Some(0), "", "").is_err());
    }

    #[test]
    fn both_parsers_match_only_local_sockets_and_keep_protocols_and_listen_state() {
        let win = "Active Connections\n  Proto Local Address Foreign Address State PID\n\
                   TCP [::1]:3000 [::]:0 LISTENING 123\nUDP 0.0.0.0:3000 *:* 123\n\
                   TCP 127.0.0.1:58000 127.0.0.1:3000 ESTABLISHED 456\n";
        let unix = "p123\nf4\nPTCP\nn[::1]:3000\nTST=LISTEN\nf5\nPUDP\nn0.0.0.0:3000\n\
                    p456\nf6\nPTCP\nn127.0.0.1:58000->127.0.0.1:3000\nTST=ESTABLISHED\n";
        for records in [parse_netstat(3000, Some(0), win, ""), parse_lsof(3000, Some(0), unix, "")] {
            let rows = records.unwrap();
            assert_eq!(rows.len(), 2);
            assert!(rows.iter().all(|row| row.pid == 123));
            assert_eq!(rows[0].local_address, "[::1]:3000");
            assert_eq!(rows[0].state, "LISTENING");
            assert_eq!(rows[1].protocol, "UDP");
        }
        assert!(parse_lsof(1234, Some(0), unix, "").unwrap().is_empty());
        assert!(parse_netstat(1234, Some(0), win, "").unwrap().is_empty());
    }

    fn port_fixture() -> (PortTarget, PortProcessInfo) {
        let target = PortTarget {
            pid: 23457,
            port: 3000,
            instance_id: "created-A".into(),
            protocol: "TCP".into(),
            local_address: "127.0.0.1:3000".into(),
            managed_process_id: Some("project-1".into()),
        };
        let row = PortProcessInfo {
            pid: target.pid,
            name: "sample".into(),
            path: None,
            instance_id: Some(target.instance_id.clone()),
            protocol: target.protocol.clone(),
            local_address: target.local_address.clone(),
            state: "LISTENING".into(),
            is_devdock_managed: true,
            managed_process_id: target.managed_process_id.clone(),
            project_name: None,
            command_name: None,
        };
        (target, row)
    }

    #[test]
    fn port_stop_rejects_reused_pid_moved_socket_exited_or_unknown_instance() {
        let (target, row) = port_fixture();
        for rows in [
            vec![],
            vec![PortProcessInfo { pid: 123, ..row.clone() }],
            vec![PortProcessInfo { instance_id: Some("created-B".into()), ..row.clone() }],
            vec![PortProcessInfo { instance_id: None, ..row.clone() }],
            vec![PortProcessInfo { managed_process_id: Some("project-2".into()), ..row.clone() }],
            vec![PortProcessInfo { managed_process_id: None, ..row.clone() }],
            vec![PortProcessInfo { local_address: "*:4000".into(), ..row.clone() }],
            vec![PortProcessInfo { protocol: "UDP".into(), ..row.clone() }],
        ] {
            assert!(stop_checked(&target, |_| Ok(rows), |_| panic!("unexpected stop")).is_err());
        }
        assert!(stop_checked(&target, |_| Err("denied".into()), |_| panic!("unexpected stop")).is_err());
        for pid in [0, 1, 4, std::process::id()] {
            let protected = PortTarget { pid, ..target.clone() };
            let protected_row = PortProcessInfo { pid, ..row.clone() };
            assert!(stop_checked(&protected, |_| Ok(vec![protected_row]), |_| panic!("unexpected stop")).is_err());
        }
        assert!(serde_json::from_str::<PortTarget>(r#"{"pid":23457}"#).is_err());
    }

    #[test]
    fn verified_target_is_dispatched_once_without_pid_fallback() {
        let (target, row) = port_fixture();
        for success in [false, true] {
            let mut calls = 0;
            let result = stop_checked(
                &target,
                |port| {
                    assert_eq!(port, 3000);
                    Ok(vec![row.clone()])
                },
                |current| {
                    assert_eq!(current.managed_process_id.as_deref(), Some("project-1"));
                    calls += 1;
                    if success { Ok(true) } else { Err("failed".into()) }
                },
            );
            assert_eq!(result.is_ok(), success);
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn instance_identifiers_use_creation_time_even_with_parentheses_in_names() {
        let stat = "321 (job ) name) R 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 7654321 444";
        assert_eq!(linux_start_time(stat).as_deref(), Some("7654321"));
        assert!(linux_start_time("321 (bad) R").is_none());
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        assert!(process_instance(std::process::id()).is_some());
    }

    #[test]
    fn test_scan_listening_port() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("Failed to bind ephemeral port");
        let local_port = listener.local_addr().unwrap().port();
        let state = ProjectProcessState::default();
        let processes = find_processes(local_port, &state).expect("Failed to find processes");
        assert!(!processes.is_empty(), "Should find the listener process for port {local_port}");
        let my_pid = std::process::id();
        assert!(
            processes.iter().any(|p| p.pid == my_pid && p.instance_id.is_none()),
            "Should include current test process PID {my_pid}"
        );
        drop(listener);
    }
}
