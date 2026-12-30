use std::{
    collections::{HashMap, VecDeque},
    io::{BufRead, BufReader},
    net::TcpListener,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
use encoding_rs::GBK;

use crate::storage::{
    history_repository::{save_devdock_run_history_record, DevDockRunHistoryRecord},
    AppDatabase,
};

use super::super::project::read_project_manifest;
use super::super::project_executor::{build_process_command, resolve_executable, ResolvedCommand};
use super::log_parser::{append_detected_ports, append_detected_urls, MAX_DETECTED_PORTS};
use super::{
    ProjectProcessLogLine, ProjectProcessLogs, ProjectProcessSnapshot, ProjectProcessStatus,
    StartProjectCommandPayload, StartProjectProcessPayload,
};

mod launch;
pub mod update;

pub(super) const LOG_LIMIT: usize = 500;
const PROCESS_LIMIT: usize = 40;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[cfg(windows)]
struct WindowsJobHandle {
    handle: std::os::windows::io::RawHandle,
}

#[cfg(windows)]
unsafe impl Send for WindowsJobHandle {}
#[cfg(windows)]
unsafe impl Sync for WindowsJobHandle {}

#[cfg(windows)]
impl WindowsJobHandle {
    fn new() -> Option<Self> {
        use std::os::windows::io::RawHandle;
        use std::ptr::null_mut;

        #[repr(C)]
        struct JOBOBJECT_BASIC_LIMIT_INFORMATION {
            per_process_user_time_limit: i64,
            per_job_user_time_limit: i64,
            limit_flags: u32,
            minimum_working_set_size: usize,
            maximum_working_set_size: usize,
            active_process_limit: u32,
            affinity: usize,
            priority_class: u32,
            scheduling_class: u32,
        }

        #[repr(C)]
        struct IO_COUNTERS {
            read_operation_count: u64,
            write_operation_count: u64,
            other_operation_count: u64,
            read_transfer_count: u64,
            write_transfer_count: u64,
            other_transfer_count: u64,
        }

        #[repr(C)]
        struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            basic_limit_information: JOBOBJECT_BASIC_LIMIT_INFORMATION,
            io_info: IO_COUNTERS,
            process_memory_limit: usize,
            job_memory_limit: usize,
            peak_process_memory_limit: usize,
            peak_job_memory_limit: usize,
        }

        const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
        const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;

        extern "system" {
            fn CreateJobObjectW(lpJobAttributes: *mut std::ffi::c_void, lpName: *const u16) -> RawHandle;
            fn SetInformationJobObject(
                hJob: RawHandle,
                JobObjectInformationClass: i32,
                lpJobObjectInformation: *const std::ffi::c_void,
                cbJobObjectInformationLength: u32,
            ) -> i32;
            fn CloseHandle(hObject: RawHandle) -> i32;
        }

        unsafe {
            let handle = CreateJobObjectW(null_mut(), std::ptr::null());
            if handle.is_null() || handle == -1isize as RawHandle {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ret = SetInformationJobObject(
                handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                &info as *const _ as *const std::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ret == 0 {
                CloseHandle(handle);
                return None;
            }
            Some(Self { handle })
        }
    }

    fn assign_process(&self, process_handle: std::os::windows::io::RawHandle) -> bool {
        extern "system" {
            fn AssignProcessToJobObject(
                hJob: std::os::windows::io::RawHandle,
                hProcess: std::os::windows::io::RawHandle,
            ) -> i32;
        }
        unsafe { AssignProcessToJobObject(self.handle, process_handle) != 0 }
    }
}

#[cfg(windows)]
impl Drop for WindowsJobHandle {
    fn drop(&mut self) {
        extern "system" {
            fn CloseHandle(hObject: std::os::windows::io::RawHandle) -> i32;
        }
        unsafe {
            if !self.handle.is_null() && self.handle != -1isize as std::os::windows::io::RawHandle {
                CloseHandle(self.handle);
            }
        }
    }
}

pub struct ProjectProcessState {
    launches: Arc<launch::LaunchGate>,
    trees: update::TreeMembership,
    next_id: AtomicU64,
    processes: Mutex<HashMap<String, ManagedProcess>>,
    #[cfg(windows)]
    job_handle: Option<WindowsJobHandle>,
}

impl ProjectProcessState {
    fn reserve_start(&self, path: &str, command: &str) -> Result<launch::LaunchPermit<'_>, String> {
        self.launches.reserve(launch_key(path, command))
    }

    pub(super) fn cancel_exit(&self) -> Result<(), String> {
        self.launches.cancel_exit()
    }

    pub(super) fn find_managed_meta_by_pid(
        &self,
        pid: u32,
    ) -> Result<Option<(String, String, String)>, String> {
        let processes = self.processes.lock().map_err(|_| "无法确认受管进程。")?;
        for process in processes.values().filter(|p| p.meta.pid == pid && process_is_active(p)) {
            let mut child = process.child.lock().map_err(|_| "无法确认进程实例。")?;
            if child.try_wait().map_err(|e| e.to_string())?.is_none() {
                return Ok(Some((
                    process.meta.id.clone(),
                    process.meta.project_name.clone(),
                    process.meta.command_name.clone().unwrap_or_else(|| process.meta.script_name.clone()),
                )));
            }
        }
        Ok(None)
    }
}

impl Default for ProjectProcessState {
    fn default() -> Self {
        Self {
            launches: Arc::default(),
            trees: update::TreeMembership::default(),
            next_id: AtomicU64::new(0),
            processes: Mutex::new(HashMap::new()),
            #[cfg(windows)]
            job_handle: WindowsJobHandle::new(),
        }
    }
}

impl Drop for ProjectProcessState {
    fn drop(&mut self) {
        if let Ok(processes) = self.processes.lock() {
            for process in processes.values() {
                let _ = stop_process(process);
            }
        }
    }
}

pub(super) struct ManagedProcess {
    pub(super) child: Arc<Mutex<Child>>,
    pub(super) logs: Arc<Mutex<LogBuffer>>,
    pub(super) detected_ports: Arc<Mutex<Vec<u16>>>,
    pub(super) detected_urls: Arc<Mutex<Vec<String>>>,
    pub(super) status: Arc<Mutex<ProjectProcessStatus>>,
    pub(super) meta: ProjectProcessMeta,
}

#[derive(Clone)]
pub(super) struct ProjectProcessMeta {
    pub(super) id: String,
    pub(super) project_path: String,
    pub(super) project_name: String,
    pub(super) script_name: String,
    pub(super) command: String,
    pub(super) package_manager: String,
    pub(super) pid: u32,
    pub(super) started_at: u128,
    pub(super) command_id: Option<String>,
    pub(super) command_name: Option<String>,
    pub(super) executor: Option<String>,
    pub(super) working_directory: Option<String>,
    pub(super) config_revision: Option<String>,
}

pub(super) fn list_processes(
    state: &ProjectProcessState,
) -> Result<Vec<ProjectProcessSnapshot>, String> {
    let mut processes = state
        .processes
        .lock()
        .map_err(|_| "读取进程列表失败。".to_string())?;
    prune_finished_processes(&mut processes);
    let mut latest = HashMap::<String, ProjectProcessSnapshot>::new();
    for snapshot in processes.values().map(snapshot_process) {
        let key = launch_key(
            &snapshot.project_path,
            snapshot
                .command_id
                .as_deref()
                .unwrap_or(&snapshot.script_name),
        );
        let replace = latest.get(&key).map_or(true, |current| {
            (snapshot.started_at, snapshot.id.as_str())
                > (current.started_at, current.id.as_str())
        });
        if replace {
            latest.insert(key, snapshot);
        }
    }
    let mut snapshots = latest.into_values().collect::<Vec<_>>();
    snapshots.sort_by(|left, right| right.started_at.cmp(&left.started_at));
    Ok(snapshots)
}

pub(super) fn stop_process_by_id(
    state: &ProjectProcessState,
    process_id: &str,
) -> Result<ProjectProcessSnapshot, String> {
    let process = find_process(state, process_id)?;
    stop_process(&process)?;
    Ok(snapshot_process(&process))
}

pub(super) fn stop_all_processes(
    state: &ProjectProcessState,
    for_exit: bool,
) -> Result<Vec<ProjectProcessSnapshot>, String> {
    state.launches.stop_all(for_exit, || stop_registered(state))
}

fn stop_registered(state: &ProjectProcessState) -> Result<Vec<ProjectProcessSnapshot>, String> {
    let processes = state
        .processes
        .lock()
        .map_err(|_| "读取进程状态失败。".to_string())?
        .values()
        .map(clone_process)
        .collect::<Vec<_>>();
    let mut snapshots = Vec::new();
    let mut failures = Vec::new();

    for process in &processes {
        if let Err(error) = stop_process(process) {
            failures.push(format!(
                "{} · {}: {}",
                process.meta.project_name, process.meta.script_name, error
            ));
        } else {
            snapshots.push(snapshot_process(process));
        }
    }

    {
        let mut entries = state.processes.lock().map_err(|_| "清理进程状态失败。")?;
        for snapshot in &snapshots {
            entries.remove(&snapshot.id);
        }
    }

    if !failures.is_empty() {
        return Err(format!(
            "以下进程未能完全停止:\n{}",
            failures.join("\n")
        ));
    }

    Ok(snapshots)
}

pub(super) fn restart_process(
    state: &ProjectProcessState,
    process_id: &str,
    database: Option<AppDatabase>,
) -> Result<ProjectProcessSnapshot, String> {
    let process = find_process(state, process_id)?;
    let meta = process.meta.clone();
    let command = meta.command_id.clone().unwrap_or_else(|| format!("package:{}", meta.script_name));
    let _permit = state.reserve_start(&meta.project_path, &command)?;
    // Stop-all may have completed between the original lookup and reservation.
    let process = find_process(state, process_id)?;
    stop_process(&process)?;
    if let Some(command_id) = meta.command_id {
        start_reserved_command(
            StartProjectCommandPayload {
                expected_revision: None,
                project_path: meta.project_path,
                command_id,
            },
            state,
            database,
        )
    } else {
        start_reserved_script(
            StartProjectProcessPayload {
                project_path: meta.project_path,
                project_name: Some(meta.project_name),
                script_name: meta.script_name,
                package_manager: meta.package_manager,
            },
            state,
            database,
        )
    }
}

pub(super) fn load_process_logs(
    state: &ProjectProcessState,
    process_id: &str,
    previous_revision: Option<&str>,
) -> Result<ProjectProcessLogs, String> {
    let process = find_process(state, process_id)?;
    let (revision, lines) = {
        let logs = process.logs.lock().map_err(|_| "读取进程日志失败。".to_string())?;
        let revision = log_revision(&logs);
        let lines = if previous_revision == Some(revision.as_str()) { None } else { Some(logs.iter().cloned().collect()) };
        (revision, lines)
    };
    Ok(ProjectProcessLogs { revision, process: snapshot_process(&process), lines })
}

fn log_revision(logs: &VecDeque<ProjectProcessLogLine>) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for line in logs {
        line.timestamp.hash(&mut hash);
        line.stream.hash(&mut hash);
        line.text.hash(&mut hash);
    }
    hash.finish().to_string()
}

pub(super) fn start_process(
    payload: StartProjectProcessPayload,
    state: &ProjectProcessState,
    database: Option<AppDatabase>,
) -> Result<ProjectProcessSnapshot, String> {
    let _permit = state.reserve_start(&payload.project_path, &format!("package:{}", payload.script_name))?;
    start_reserved_script(payload, state, database)
}

fn start_reserved_script(
    payload: StartProjectProcessPayload,
    state: &ProjectProcessState,
    database: Option<AppDatabase>,
) -> Result<ProjectProcessSnapshot, String> {
    if !is_safe_script_name(&payload.script_name) {
        return Err("脚本名称包含不支持的字符。".to_string());
    }

    if let Some(existing) = find_active_script(state, &payload.project_path, &format!("package:{}", payload.script_name))? {
        return Ok(snapshot_process(&existing));
    }

    let manifest = read_project_manifest(&payload.project_path)?;
    let script = manifest
        .scripts
        .iter()
        .find(|script| script.name == payload.script_name)
        .ok_or_else(|| "package.json 中未找到该脚本。".to_string())?;
    let package_manager = package_manager_command(&payload.package_manager);
    let command_label = format!("{} run {}", package_manager, script.name);
    let project_name = payload
        .project_name
        .or(manifest.name)
        .unwrap_or_else(|| display_name_from_path(&payload.project_path));

    let mut command = package_manager_process_command(&package_manager, &script.name);
    configure_managed_command(&mut command, &payload.project_path);

    let mut processes = state.processes.lock().map_err(|_| "保存进程状态失败。")?;
    let mut child = command
        .spawn()
        .map_err(|e| format!("启动命令失败: {}", e))?;
    update::register(state, &child);
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(child));
    let logs = Arc::new(Mutex::new(LogBuffer::default()));
    let detected_ports = Arc::new(Mutex::new(Vec::new()));
    let detected_urls = Arc::new(Mutex::new(Vec::new()));
    let status = Arc::new(Mutex::new(ProjectProcessStatus {
        state: "running".to_string(),
        exit_code: None,
        exited_at: None,
    }));
    let id = format!("proc-{}-{}", now_millis(), state.next_id.fetch_add(1, Ordering::Relaxed));
    let meta = ProjectProcessMeta {
        id,
        project_path: payload.project_path,
        project_name,
        script_name: script.name.clone(),
        command: crate::diagnostics::diagnostic(&command_label),
        package_manager,
        pid,
        started_at: now_millis(),
        command_id: None,
        command_name: None,
        executor: None,
        working_directory: None,
        config_revision: None,
    };

    push_system_log(&logs, &detected_ports, &detected_urls, format!("准备执行：{}", meta.command));
    push_system_log(&logs, &detected_ports, &detected_urls, format!("工作目录：{}", meta.project_path));
    push_system_log(&logs, &detected_ports, &detected_urls, format!("进程已启动，PID {pid}"));

    if let Some(stdout) = stdout {
        spawn_log_reader(
            stdout,
            "stdout",
            Arc::clone(&logs),
            Arc::clone(&detected_ports),
            Arc::clone(&detected_urls),
        );
    }
    if let Some(stderr) = stderr {
        spawn_log_reader(
            stderr,
            "stderr",
            Arc::clone(&logs),
            Arc::clone(&detected_ports),
            Arc::clone(&detected_urls),
        );
    }
    spawn_waiter(
        Arc::clone(&child),
        Arc::clone(&status),
        Arc::clone(&logs),
        Arc::clone(&detected_ports),
        Arc::clone(&detected_urls),
        false,
        meta.clone(),
        database,
    );

    let managed = ManagedProcess {
        child,
        logs,
        detected_ports,
        detected_urls,
        status,
        meta,
    };
    let snapshot = snapshot_process(&managed);
    processes.insert(snapshot.id.clone(), managed);
    prune_finished_processes(&mut processes);
    Ok(snapshot)
}

pub(super) fn start_resolved_command(
    payload: StartProjectCommandPayload,
    state: &ProjectProcessState,
    database: Option<AppDatabase>,
) -> Result<ProjectProcessSnapshot, String> {
    let mut payload = payload;
    if !payload.command_id.contains(':') {
        payload.command_id = format!("config:{}", payload.command_id);
    }
    let _permit = state.reserve_start(&payload.project_path, &payload.command_id)?;
    start_reserved_command(payload, state, database)
}

fn start_reserved_command(
    payload: StartProjectCommandPayload,
    state: &ProjectProcessState,
    database: Option<AppDatabase>,
) -> Result<ProjectProcessSnapshot, String> {
    if let Some(existing) = find_active_script(state, &payload.project_path, &payload.command_id)? {
        return Ok(snapshot_process(&existing));
    }
    let manifest = read_project_manifest(&payload.project_path)?;
    let resolved = resolve_executable(&payload.project_path, &payload.command_id)?;
    if payload.expected_revision.as_ref().is_some_and(|expected| expected != &resolved.config_revision) {
        return Err("PROJECT_CONFIG_CHANGED".into());
    }
    let project_name = manifest.name.unwrap_or_else(|| display_name_from_path(&payload.project_path));
    let mut command = build_process_command(&resolved);
    configure_managed_command(&mut command, resolved.working_directory.to_string_lossy().as_ref());
    spawn_resolved_process(state, payload.project_path, project_name, resolved, command, database)
}

fn spawn_resolved_process(
    state: &ProjectProcessState,
    project_path: String,
    project_name: String,
    resolved: ResolvedCommand,
    mut command: Command,
    database: Option<AppDatabase>,
) -> Result<ProjectProcessSnapshot, String> {
    let mut processes = state.processes.lock().map_err(|_| "保存进程状态失败。")?;
    let mut child = command.spawn().map_err(|error| format!("SPAWN_FAILED: {error}"))?;
    update::register(state, &child);
    let pid = child.id();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let child = Arc::new(Mutex::new(child));
    let logs = Arc::new(Mutex::new(LogBuffer::default()));
    let detected_ports = Arc::new(Mutex::new(Vec::new()));
    let detected_urls = Arc::new(Mutex::new(Vec::new()));
    let status = Arc::new(Mutex::new(ProjectProcessStatus { state: "running".to_string(), exit_code: None, exited_at: None }));
    let id = format!("run-{}-{}", now_millis(), state.next_id.fetch_add(1, Ordering::Relaxed));
    let meta = ProjectProcessMeta {
        id,
        project_path,
        project_name,
        script_name: resolved.command_id.clone(),
        command: crate::diagnostics::diagnostic(&resolved.command_preview),
        package_manager: resolved.executor.clone(),
        pid,
        started_at: now_millis(),
        command_id: Some(resolved.command_id),
        command_name: Some(resolved.command_name),
        executor: Some(resolved.executor),
        working_directory: Some(resolved.working_directory.to_string_lossy().to_string()),
        config_revision: Some(resolved.config_revision),
    };
    push_system_log(&logs, &detected_ports, &detected_urls, format!("准备执行：{}", meta.command));
    if let Some(directory) = &meta.working_directory {
        push_system_log(&logs, &detected_ports, &detected_urls, format!("工作目录：{directory}"));
    }
    push_system_log(&logs, &detected_ports, &detected_urls, format!("进程已启动，PID {pid}"));
    if let Some(stdout) = stdout { spawn_log_reader(stdout, "stdout", Arc::clone(&logs), Arc::clone(&detected_ports), Arc::clone(&detected_urls)); }
    if let Some(stderr) = stderr { spawn_log_reader(stderr, "stderr", Arc::clone(&logs), Arc::clone(&detected_ports), Arc::clone(&detected_urls)); }
    spawn_waiter(
        Arc::clone(&child),
        Arc::clone(&status),
        Arc::clone(&logs),
        Arc::clone(&detected_ports),
        Arc::clone(&detected_urls),
        true,
        meta.clone(),
        database,
    );
    let managed = ManagedProcess { child, logs, detected_ports, detected_urls, status, meta };
    let snapshot = snapshot_process(&managed);
    processes.insert(snapshot.id.clone(), managed);
    prune_finished_processes(&mut processes);
    Ok(snapshot)
}

fn find_process(state: &ProjectProcessState, process_id: &str) -> Result<ManagedProcess, String> {
    let processes = state
        .processes
        .lock()
        .map_err(|_| "读取进程状态失败。".to_string())?;
    processes
        .get(process_id)
        .map(clone_process)
        .ok_or_else(|| "进程不存在或已被清理。".to_string())
}

fn launch_key(path: &str, command: &str) -> String {
    format!("{}::{command}", crate::project_path::identity(path))
}

fn find_active_script(
    state: &ProjectProcessState,
    project_path: &str,
    command_id: &str,
) -> Result<Option<ManagedProcess>, String> {
    let key = launch_key(project_path, command_id);
    let processes = state.processes.lock().map_err(|_| "读取进程状态失败。")?;
    Ok(processes.values().find(|process| {
        let matches_command = match &process.meta.command_id {
            Some(command) => command == command_id,
            None => command_id.strip_prefix("package:") == Some(&process.meta.script_name),
        };
        matches_command
            && process_is_active(process)
            && launch_key(&process.meta.project_path, command_id) == key
    }).map(clone_process))
}

pub(super) fn stop_process(process: &ManagedProcess) -> Result<(), String> {
    if process_status(process).state != "running" {
        return Ok(());
    }

    let pid = process.meta.pid;
    // Keep the child unreaped while stopping its tree. An exited child must never
    // cause a new process with the same numeric PID to be stopped.
    let mut child = process.child.lock().map_err(|_| "无法核验受管进程。")?;
    if child.id() != pid {
        return Err("受管进程标识不匹配，已跳过。".into());
    }
    if child.try_wait().map_err(|e| e.to_string())?.is_none() {
        kill_process_tree(pid);
        if child.try_wait().map_err(|e| e.to_string())?.is_none() {
            let _ = child.kill();
        }
    }
    for _ in 0..20 {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            if let Ok(mut status) = process.status.lock() {
                status.state = "stopped".to_string();
                status.exited_at = Some(now_millis());
            }
            push_system_log(
                &process.logs,
                &process.detected_ports,
                &process.detected_urls,
                format!("进程已停止，PID {pid}"),
            );
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }

    Err(format!("STOP_FAILED: PID {pid} 仍未结束"))
}

fn extract_port_from_url(url: &str) -> Option<u16> {
    let without_protocol = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host_and_port = without_protocol.split('/').next()?;
    let index = host_and_port.rfind(':')?;
    host_and_port[index + 1..].parse::<u16>().ok()
}

pub(super) fn snapshot_process(process: &ManagedProcess) -> ProjectProcessSnapshot {
    let logs = process.logs.lock().ok();
    let mut ports = process.detected_ports.lock().map(|ports| ports.clone()).unwrap_or_default();
    let urls = process.detected_urls.lock().map(|urls| urls.clone()).unwrap_or_default();
    let status = process_status(process);

    // If ports is empty but urls contains a port, sync it
    if ports.is_empty() {
        for url in &urls {
            if let Some(port) = extract_port_from_url(url) {
                if !ports.contains(&port) {
                    ports.push(port);
                }
            }
        }
        if !ports.is_empty() {
            if let Ok(mut lock) = process.detected_ports.lock() {
                *lock = ports.clone();
            }
        }
    }

    // When process is running and multiple ports were detected, prune non-listening ports
    // if at least one port is actively listening on the host.
    if status.state == "running" && ports.len() > 1 {
        let listening: Vec<u16> = ports.iter().copied().filter(|port| is_port_listening(*port)).collect();
        if !listening.is_empty() && listening.len() < ports.len() {
            ports = listening;
            if let Ok(mut lock) = process.detected_ports.lock() {
                *lock = ports.clone();
            }
        }
    }

    if ports.len() > MAX_DETECTED_PORTS {
        ports.truncate(MAX_DETECTED_PORTS);
    }

    let occupied_ports = if status.state == "stopped" {
        ports.iter().copied().filter(|port| is_port_listening(*port)).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    ProjectProcessSnapshot {
        id: process.meta.id.clone(),
        project_path: process.meta.project_path.clone(),
        project_name: process.meta.project_name.clone(),
        script_name: process.meta.script_name.clone(),
        command: process.meta.command.clone(),
        package_manager: process.meta.package_manager.clone(),
        pid: process.meta.pid,
        status: status.clone(),
        started_at: process.meta.started_at,
        exited_at: status.exited_at,
        exit_code: status.exit_code,
        ports,
        urls,
        log_count: logs.as_ref().map(|lines| lines.len()).unwrap_or(0),
        last_log_line: logs
            .as_ref()
            .and_then(|lines| lines.back())
            .map(|line| line.text.clone()),
        command_id: process.meta.command_id.clone(),
        command_name: process.meta.command_name.clone(),
        executor: process.meta.executor.clone(),
        command_preview: Some(process.meta.command.clone()),
        working_directory: process.meta.working_directory.clone(),
        config_revision: process.meta.config_revision.clone(),
        warning: (!occupied_ports.is_empty()).then(|| format!("进程已停止，但端口 {} 仍被占用。", occupied_ports.iter().map(u16::to_string).collect::<Vec<_>>().join(", "))),
    }
}

fn process_is_active(process: &ManagedProcess) -> bool {
    process_status(process).state == "running"
}

fn clone_process(process: &ManagedProcess) -> ManagedProcess {
    ManagedProcess {
        child: Arc::clone(&process.child),
        logs: Arc::clone(&process.logs),
        detected_ports: Arc::clone(&process.detected_ports),
        detected_urls: Arc::clone(&process.detected_urls),
        status: Arc::clone(&process.status),
        meta: process.meta.clone(),
    }
}

fn process_status(process: &ManagedProcess) -> ProjectProcessStatus {
    process.status.lock().map(|status| status.clone()).unwrap_or(ProjectProcessStatus {
        state: "unknown".to_string(),
        exit_code: None,
        exited_at: None,
    })
}

fn prune_finished_processes(processes: &mut HashMap<String, ManagedProcess>) {
    while processes.len() > PROCESS_LIMIT {
        let removable_id = processes
            .values()
            .filter(|process| process_status(process).state != "running")
            .min_by_key(|process| process.meta.started_at)
            .map(|process| process.meta.id.clone());
        if let Some(id) = removable_id {
            processes.remove(&id);
        } else {
            break;
        }
    }
}

fn push_system_log(
    logs: &Arc<Mutex<LogBuffer>>,
    detected_ports: &Arc<Mutex<Vec<u16>>>,
    detected_urls: &Arc<Mutex<Vec<String>>>,
    text: String,
) {
    push_log(
        logs,
        detected_ports,
        detected_urls,
        ProjectProcessLogLine { stream: "system".to_string(), text, timestamp: now_millis() },
    );
}

pub(super) fn push_log(
    logs: &Arc<Mutex<LogBuffer>>,
    detected_ports: &Arc<Mutex<Vec<u16>>>,
    detected_urls: &Arc<Mutex<Vec<String>>>,
    mut line: ProjectProcessLogLine,
) {
    if let Ok(mut ports) = detected_ports.lock() {
        append_detected_ports(&line.text, &mut ports);
        ports.sort_unstable();
    }
    if let Ok(mut urls) = detected_urls.lock() {
        append_detected_urls(&line.text, &mut urls);
    }
    line.text = crate::diagnostics::diagnostic(&line.text);
    if let Ok(mut logs) = logs.lock() {
        logs.append(line);
    }
}

pub(super) fn silent_command(program: &str) -> Command {
    let mut command = Command::new(program);
    hide_command_window(&mut command);
    command
}

pub(super) fn configure_managed_command(command: &mut Command, project_path: &str) {
    hide_command_window(command);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .current_dir(project_path)
        // Do not let npx download missing packages from a managed script. Its installer
        // can spawn an untracked Windows Terminal window; dependencies should be installed
        // explicitly in the project before DevDock starts the script.
        .env("npm_config_yes", "false")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
}

#[cfg(windows)]
fn hide_command_window(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_command_window(_command: &mut Command) {}

fn kill_process_tree(pid: u32) {
    #[cfg(target_os = "windows")]
    {
        let _ = silent_command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        // The caller holds the unreaped Child. Only signal the private group
        // created by configure_managed_command, including nested workers.
        let Ok(leader) = libc::pid_t::try_from(pid) else {
            return;
        };
        if leader > 1 && unsafe { libc::getpgid(leader) } == leader {
            unsafe {
                libc::killpg(leader, libc::SIGTERM);
            }
        }
    }
}

fn is_port_listening(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_err() || TcpListener::bind(("::1", port)).is_err()
}

fn package_manager_command(package_manager: &str) -> String {
    if matches!(package_manager, "corepack pnpm" | "corepack yarn") {
        return package_manager.to_string();
    }
    let name = package_manager.split('@').next().unwrap_or(package_manager).trim();
    let has_version = package_manager.contains('@');
    match (name, has_version) {
        ("pnpm", true) => "corepack pnpm",
        ("yarn", true) => "corepack yarn",
        ("pnpm", false) => "pnpm",
        ("yarn", false) => "yarn",
        ("bun", _) => "bun",
        _ => "npm",
    }
    .to_string()
}

pub(super) fn package_manager_process_command(package_manager: &str, script_name: &str) -> Command {
    #[cfg(target_os = "windows")]
    {
        let mut command = silent_command("cmd");
        command.args([
            "/D",
            "/S",
            "/C",
            &format!("{} run {}", package_manager, script_name),
        ]);
        command
    }

    #[cfg(not(target_os = "windows"))]
    {
        let mut parts = package_manager.split_whitespace();
        let program = parts.next().unwrap_or("npm");
        let mut command = silent_command(program);
        command.args(parts);
        command.args(["run", script_name]);
        command
    }
}

fn is_safe_script_name(script_name: &str) -> bool {
    !script_name.is_empty()
        && script_name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-' | '.'))
}

fn display_name_from_path(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty())
        .next_back()
        .unwrap_or(path)
        .to_string()
}

pub(super) fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}

#[cfg(any(not(windows), test))]
pub(super) fn pid_is_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        extern "system" {
            fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: i32, dwProcessId: u32) -> *mut std::ffi::c_void;
            fn GetExitCodeProcess(hProcess: *mut std::ffi::c_void, lpExitCode: *mut u32) -> i32;
            fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
            fn GetLastError() -> u32;
        }

        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        const STILL_ACTIVE: u32 = 259;
        const ERROR_ACCESS_DENIED: u32 = 5;

        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                // If access is denied, the process exists and is alive (e.g. elevated or different user)
                return GetLastError() == ERROR_ACCESS_DENIED;
            }
            let mut exit_code: u32 = 0;
            let ok = GetExitCodeProcess(handle, &mut exit_code);
            CloseHandle(handle);
            ok != 0 && exit_code == STILL_ACTIVE
        }
    }

    #[cfg(not(windows))]
    {
        // On Unix, kill(pid, 0) checks if process exists without sending signal
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }
}

const LINE_BYTES: usize = 8 * 1024;
const RING_BYTES: usize = 256 * 1024;
const TOTAL_LOG_BYTES: usize = 16 * 1024 * 1024;
static RETAINED_LOG_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Default)]
pub(super) struct LogBuffer {
    lines: VecDeque<ProjectProcessLogLine>,
    bytes: usize,
}

impl std::ops::Deref for LogBuffer {
    type Target = VecDeque<ProjectProcessLogLine>;
    fn deref(&self) -> &Self::Target { &self.lines }
}

impl Drop for LogBuffer {
    fn drop(&mut self) {
        RETAINED_LOG_BYTES.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

impl LogBuffer {
    fn append(&mut self, mut line: ProjectProcessLogLine) {
        line.text.shrink_to_fit();
        let size = line.text.len() + line.stream.len();
        if size > RING_BYTES { return; }
        loop {
            if self.lines.len() < LOG_LIMIT && self.bytes + size <= RING_BYTES
                && RETAINED_LOG_BYTES.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                    (used + size <= TOTAL_LOG_BYTES).then_some(used + size)
                }).is_ok()
            {
                self.bytes += size;
                self.lines.push_back(line);
                return;
            }
            let Some(old) = self.lines.pop_front() else { return };
            let freed = old.text.len() + old.stream.len();
            self.bytes -= freed;
            RETAINED_LOG_BYTES.fetch_sub(freed, Ordering::Relaxed);
        }
    }
}

// Keep draining the pipe after the prefix fills so a long line cannot block the child.
fn read_log_line(reader: &mut impl BufRead, bytes: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
    bytes.clear();
    let mut clipped = false;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() { return Ok((!bytes.is_empty()).then_some(clipped)); }
        let newline = chunk.iter().position(|&b| b == b'\n');
        let len = newline.unwrap_or(chunk.len());
        let keep = (LINE_BYTES - bytes.len()).min(len);
        bytes.extend_from_slice(&chunk[..keep]);
        clipped |= keep < len;
        reader.consume(len + usize::from(newline.is_some()));
        if newline.is_some() { return Ok(Some(clipped)); }
    }
}

pub(super) fn spawn_log_reader<R>(
    reader: R,
    stream: &'static str,
    logs: Arc<Mutex<LogBuffer>>,
    detected_ports: Arc<Mutex<Vec<u16>>>,
    detected_urls: Arc<Mutex<Vec<String>>>,
) where
    R: std::io::Read + Send + 'static,
{
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut bytes = Vec::new();
        while let Ok(Some(clipped)) = read_log_line(&mut reader, &mut bytes) {
            if bytes.last() == Some(&b'\r') { bytes.pop(); }
            let mut line = decode_process_output(&bytes);
            if clipped { line.push('…'); }
            push_log(
                &logs,
                &detected_ports,
                &detected_urls,
                ProjectProcessLogLine {
                    stream: stream.to_string(),
                    text: line,
                    timestamp: now_millis(),
                },
            );
        }
    });
}

pub(super) fn decode_process_output(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    #[cfg(windows)]
    {
        let (decoded, _) = GBK.decode_without_bom_handling(bytes);
        decoded.into_owned()
    }
    #[cfg(not(windows))]
    String::from_utf8_lossy(bytes).into_owned()
}

pub(super) fn spawn_waiter(
    child: Arc<Mutex<Child>>,
    status: Arc<Mutex<ProjectProcessStatus>>,
    logs: Arc<Mutex<LogBuffer>>,
    detected_ports: Arc<Mutex<Vec<u16>>>,
    detected_urls: Arc<Mutex<Vec<String>>>,
    classify_exit: bool,
    meta: ProjectProcessMeta,
    database: Option<AppDatabase>,
) {
    thread::spawn(move || loop {
        let result = child
            .lock()
            .ok()
            .and_then(|mut child| child.try_wait().ok())
            .flatten();
        if let Some(exit_status) = result {
            let final_status = if let Ok(mut status) = status.lock() {
                let exit_code = exit_status.code();
                if status.state == "running" {
                    status.state = if classify_exit {
                        if exit_status.success() {
                            "succeeded"
                        } else {
                            "failed"
                        }
                    } else {
                        "exited"
                    }
                    .to_string();
                }
                status.exit_code = exit_code;
                status.exited_at = Some(now_millis());
                status.clone()
            } else {
                ProjectProcessStatus {
                    state: "exited".to_string(),
                    exit_code: exit_status.code(),
                    exited_at: Some(now_millis()),
                }
            };
            let exit_description = exit_status.code().map_or_else(
                || "进程已退出，未返回退出码".to_string(),
                |code| format!("进程已退出，退出码 {code}"),
            );
            push_system_log(&logs, &detected_ports, &detected_urls, exit_description);

            if let Some(db) = database {
                let last_line = logs
                    .lock()
                    .ok()
                    .and_then(|lines| lines.back().map(|line| line.text.clone()));
                let duration_ms = (now_millis().saturating_sub(meta.started_at)) as i64;
                let record = DevDockRunHistoryRecord {
                    id: meta.id.clone(),
                    project_path: meta.project_path.clone(),
                    project_name: meta.project_name.clone(),
                    command_id: meta
                        .command_id
                        .clone()
                        .unwrap_or_else(|| meta.script_name.clone()),
                    command_name: meta
                        .command_name
                        .clone()
                        .unwrap_or_else(|| meta.script_name.clone()),
                    executor: meta
                        .executor
                        .clone()
                        .unwrap_or_else(|| meta.package_manager.clone()),
                    command_preview: Some(meta.command.clone()),
                    config_revision: meta.config_revision.clone(),
                    working_directory: meta.working_directory.as_ref().and_then(|directory| {
                        let base = crate::project_path::identity(&meta.project_path);
                        let folder = crate::project_path::identity(directory);
                        std::path::Path::new(&folder).strip_prefix(base).ok()
                            .map(|relative| if relative.as_os_str().is_empty() { ".".into() } else { relative.display().to_string() })
                    }),
                    exit_code: final_status.exit_code,
                    status: final_status.state,
                    started_at: meta.started_at as i64,
                    duration_ms,
                    last_log_line: last_line,
                    expires_at: None,
                };
                let _ = save_devdock_run_history_record(&db, &record);
            }
            break;
        }
        if status
            .lock()
            .map(|status| status.state != "running")
            .unwrap_or(true)
        {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    });
}

#[cfg(test)]
mod runtime_tests {
    #[test]
    fn bounded_logs_drain_large_lines_and_release_the_ring() {
        use std::io::Read;
        for size in [4096, 8192, 8 * 1024 * 1024] {
            let input = std::io::repeat(b'x').take(size).chain(&b"\nnext\n"[..]);
            let mut input = BufReader::with_capacity(1024, input);
            let mut bytes = Vec::new();
            let clipped = read_log_line(&mut input, &mut bytes).unwrap().unwrap();
            assert_eq!(clipped, size > 8192);
            assert_eq!(bytes.len(), (size as usize).min(8192));
            assert_eq!(read_log_line(&mut input, &mut bytes).unwrap(), Some(false));
            assert_eq!(&bytes, b"next");
            assert!(read_log_line(&mut input, &mut bytes).unwrap().is_none());
        }
        let mut ring = LogBuffer::default();
        for i in 0..600 {
            ring.append(ProjectProcessLogLine { stream: "stdout".into(), text: "x".repeat(2048), timestamp: i });
        }
        assert!(ring.bytes <= 256 * 1024 && ring.len() < 500);
        assert_eq!(ring.back().unwrap().timestamp, 599);
        assert_eq!(ring.iter().map(|line| line.text.len() + line.stream.len()).sum::<usize>(), ring.bytes);
    }

    #[test]
    fn diagnostic_output_never_retains_auth_headers_or_url_tokens() {
        let preview = "cmd.exe /D /S /C npm run dev --port 5173";
        assert_eq!(crate::diagnostics::diagnostic(preview), preview);
        assert_eq!(
            crate::diagnostics::diagnostic(&format!("{preview} --secret PRIVATE_TEST")),
            format!("{preview} [redacted]")
        );
        let lines = Arc::new(Mutex::new(LogBuffer::default()));
        let ports = Arc::new(Mutex::new(Vec::new()));
        let urls = Arc::new(Mutex::new(Vec::new()));
        for text in ["HTTP 401 Authorization: Bearer PRIVATE_TEST", "Local: http://localhost:5182/?token=PRIVATE_TEST",
            "error C:\\Users\\PRIVATE_TEST\\file", "error /home/PRIVATE_TEST/file", "api_key=PRIVATE_TEST"] {
            push_log(&lines, &ports, &urls, ProjectProcessLogLine {
                stream: "stderr".into(), text: text.into(), timestamp: 1,
            });
        }
        let logs = lines.lock().unwrap();
        assert!(logs[0].text.contains("HTTP 401"));
        assert!(logs.iter().all(|line| !line.text.contains("PRIVATE_TEST")));
        assert!(urls.lock().unwrap().iter().all(|url| !url.contains("PRIVATE_TEST")));
        assert!(ports.lock().unwrap().contains(&5182));
    }
    use super::*;
    #[test]
    fn rerun_rejects_replaced_package_command_before_spawn() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("package.json");
        let path = dir.path().to_str().unwrap();
        std::fs::write(&file, r#"{"scripts":{"dev":"echo first"}}"#).unwrap();
        let before = resolve_executable(path, "package:dev").unwrap();
        assert!(before.command_preview.contains("echo first"));
        std::fs::write(&file, r#"{"scripts":{"dev":"echo second"}}"#).unwrap();
        let after = resolve_executable(path, "package:dev").unwrap();
        assert_ne!(before.config_revision,after.config_revision);
        let state = ProjectProcessState::default();
        let payload = StartProjectCommandPayload {
            project_path: path.into(), command_id: "package:dev".into(), expected_revision: Some(before.config_revision),
        };
        assert!(matches!(start_resolved_command(payload, &state, None), Err(e) if e.contains("PROJECT_CONFIG_CHANGED")));
        assert!(state.processes.lock().unwrap().is_empty());
    }

    #[test]
    fn path_identity_reserves_different_case_sensitive_targets_independently() {
        let state = ProjectProcessState::default();
        let _one = state.reserve_start("/fixture/App","config:dev").unwrap();
        assert!(state.reserve_start("/fixture/app","config:dev").is_ok());
        assert!(state.reserve_start("/fixture/App/","config:dev").is_err());
    }

    #[test]
    fn launch_permits_are_independent_per_command_and_reusable_after_cancelled_exit() {
        let state = ProjectProcessState::default();
        let api = state.reserve_start("fixture", "config:api").unwrap();
        let web = state.reserve_start("fixture", "config:web").unwrap();
        drop(api);
        assert!(state.reserve_start("fixture", "config:api").is_ok());
        assert!(matches!(state.reserve_start("fixture", "config:web"), Err(e) if e.starts_with("START_IN_PROGRESS")));
        drop(web);
        stop_all_processes(&state, true).unwrap();
        assert!(matches!(state.reserve_start("fixture", "config:web"), Err(e) if e.starts_with("STOP_IN_PROGRESS")));
        state.cancel_exit().unwrap();
        assert!(state.reserve_start("fixture", "config:web").is_ok());
    }

    #[test]
    fn update_hold_excludes_starts_and_cannot_be_released_by_cancel_exit() {
        let state = ProjectProcessState::default();
        let starting = state.reserve_start("fixture", "config:dev").unwrap();
        assert!(matches!(update::stop_for_update(&state, &[]), Err(e) if e.starts_with("UPDATE_BUSY")));
        drop(starting);

        let hold = update::stop_for_update(&state, &[]).unwrap();
        state.cancel_exit().unwrap();
        assert!(matches!(state.reserve_start("fixture", "config:dev"), Err(e) if e.starts_with("STOP_IN_PROGRESS")));
        assert!(matches!(stop_all_processes(&state, true), Err(e) if e.starts_with("STOP_IN_PROGRESS")));
        drop(hold);
        assert!(state.reserve_start("fixture", "config:dev").is_ok());
    }

    #[test]
    fn duplicate_launch_has_one_owner_and_failure_releases_the_key() {
        use std::sync::Barrier;
        let state = ProjectProcessState::default();
        let barrier = Barrier::new(8);
        let owners = AtomicU64::new(0);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    barrier.wait();
                    let permit = state.reserve_start("fixture", "package:dev");
                    if permit.is_ok() {
                        owners.fetch_add(1, Ordering::Relaxed);
                    }
                    barrier.wait();
                    drop(permit);
                });
            }
        });
        assert_eq!(owners.load(Ordering::Relaxed), 1);
        let _first = state.reserve_start("fixture", "package:dev").unwrap();
        assert!(state.reserve_start("another", "package:dev").is_ok());
        assert!(state.reserve_start("fixture", "package:build").is_ok());
        assert!(start_resolved_command(StartProjectCommandPayload {
            expected_revision: None,
            project_path: "fixture".into(), command_id: "package:dev".into(),
        }, &state, None).unwrap_err().contains("START_IN_PROGRESS"));
        assert!(start_process(StartProjectProcessPayload {
            project_path: "fixture".into(), project_name: None, script_name: "dev".into(), package_manager: "npm".into(),
        }, &state, None).unwrap_err().contains("START_IN_PROGRESS"));
        drop(_first);
        let dir = tempfile::tempdir().unwrap();
        let project_path = dir.path().to_string_lossy().into_owned();
        let failed = start_resolved_command(StartProjectCommandPayload {
            expected_revision: None,
            project_path: project_path.clone(), command_id: "config:unknown".into(),
        }, &state, None);
        assert!(failed.is_err());
        assert!(state.reserve_start(&project_path, "config:unknown").is_ok());
    }

    #[test]
    fn stop_all_waits_for_registration_and_refuses_overlapping_launches() {
        let state = ProjectProcessState::default();
        let permit = state.reserve_start("fixture", "package:dev").unwrap();
        let (send, recv) = std::sync::mpsc::channel();
        thread::scope(|scope| {
            scope.spawn(|| {
                send.send(stop_all_processes(&state, false)).unwrap();
            });
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while state.reserve_start("other", "package:build").is_ok() {
                assert!(recv.try_recv().is_err(), "stop-all completed before registration");
                assert!(std::time::Instant::now() < deadline);
                thread::yield_now();
            }
            assert!(recv.try_recv().is_err());
            drop(permit);
            assert!(recv.recv_timeout(Duration::from_secs(2)).unwrap().is_ok());
        });
        assert!(state.reserve_start("fixture", "package:dev").is_ok());
    }

    #[test]
    fn registered_singleton_survives_a_failed_stop_and_exit_blocks_late_starts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().into_owned();
        let state = ProjectProcessState::default();
        let permit = state.reserve_start(&path, "package:dev").unwrap();
        #[cfg(windows)]
        let mut command = silent_command("cmd");
        #[cfg(windows)]
        command.args(["/D", "/C", "ping 127.0.0.1 -n 8 > nul"]);
        #[cfg(not(windows))]
        let mut command = silent_command("sleep");
        #[cfg(not(windows))]
        command.arg("8");
        configure_managed_command(&mut command, &path);
        let resolved = ResolvedCommand {
            command_id: "package:dev".into(), command_name: "dev".into(),
            executor: "fixture".into(), program: command.get_program().into(), args: Vec::new(),
            working_directory: dir.path().to_owned(), environment: HashMap::new(),
            command_preview: "test child".into(), config_revision: "fixture".into(),
        };
        let original = spawn_resolved_process(&state, path.clone(), "test".into(), resolved, command, None).unwrap();
        drop(permit);
        let second = start_resolved_command(StartProjectCommandPayload {
            expected_revision: None,
            project_path: format!("{path}/."), command_id: "package:dev".into(),
        }, &state, None).unwrap();
        assert_eq!(second.pid, original.pid);
        assert_eq!(state.processes.lock().unwrap().len(), 1);
        // Simulate a bad registry entry. The runtime must keep it for inspection,
        // without directing any action to that numeric PID.
        state.processes.lock().unwrap().get_mut(&original.id).unwrap().meta.pid = 0;
        assert!(stop_all_processes(&state, true).is_err());
        assert!(state.reserve_start(&path, "other").is_ok());
        state.processes.lock().unwrap().get_mut(&original.id).unwrap().meta.pid = original.pid;
        let stopped = stop_all_processes(&state, true).unwrap();
        assert_eq!(stopped.len(), 1);
        assert_eq!(stopped[0].status.state, "stopped");
        assert!(!pid_is_alive(original.pid));
        assert!(state.processes.lock().unwrap().is_empty());
        assert!(state.reserve_start(&path, "package:dev").is_err());
        state.cancel_exit().unwrap();
        assert!(state.reserve_start(&path, "package:dev").is_ok());
    }

    #[tokio::test]
    async fn update_requires_a_stable_snapshot_and_releases_the_gate_on_failure() {
        let state = Arc::new(ProjectProcessState::default());
        let busy = state.reserve_start("fixture", "launch").unwrap();
        assert!(update::stop_for_update(&state, &[]).is_err());
        drop(busy);
        assert!(update::stop_for_update(&state, &["missing".into()]).is_err());
        let first = state.clone();
        let check = state.clone();
        let result = update::guarded_install(Duration::from_secs(2), move || {
            update::stop_for_update(&first, &[])
        }, move || {
            check.cancel_exit().unwrap();
            assert!(check.reserve_start("fixture", "mid-install").is_err());
            Err("fixture installer failed".into())
        }).await;
        assert_eq!(result.unwrap_err(), "fixture installer failed");
        assert!(state.reserve_start("fixture", "recovered").is_ok());
        let retry = state.clone();
        update::guarded_install(Duration::from_secs(2), move || {
            update::stop_for_update(&retry, &[])
        }, || Ok(())).await.unwrap();
        assert!(state.reserve_start("fixture", "after-install").is_err());
    }

    #[tokio::test]
    async fn update_timeout_or_failed_stop_can_never_enter_the_installer() {
        let state = Arc::new(ProjectProcessState::default());
        let worker = state.clone();
        let calls = Arc::new(AtomicU64::new(0));
        let counter = calls.clone();
        // Hold the stop worker until the caller has actually observed the timeout.
        let (release, resume) = std::sync::mpsc::channel();
        let result = update::guarded_install(
            Duration::from_secs(1),
            move || {
                let hold = update::stop_for_update(&worker, &[])?;
                resume
                    .recv_timeout(Duration::from_secs(10))
                    .map_err(|err| err.to_string())?;
                Ok(hold)
            },
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .await;
        assert!(result.unwrap_err().contains("UPDATE_TIMEOUT"));
        assert!(state.reserve_start("fixture", "still-stopping").is_err());
        release.send(()).unwrap();
        // A timed-out worker retains the launch lock until it really finishes.
        tokio::time::timeout(Duration::from_secs(5), async {
            while state.reserve_start("fixture", "retry").is_err() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("stop worker did not release the launch lock");

        let counter = calls.clone();
        let failed = update::guarded_install(
            Duration::from_secs(1),
            || Err("stop failed".into()),
            move || {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
        )
        .await;
        assert_eq!(failed.unwrap_err(), "stop failed");
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(state.reserve_start("fixture", "retry").is_ok());
    }

    #[test]
    fn update_stops_only_confirmed_managed_processes_and_checks_their_children() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_string_lossy().into_owned();
        let state = ProjectProcessState::default();
        let mut pids = Vec::new();
        for name in ["worker", "preview"] {
            #[cfg(windows)]
            let mut command = silent_command("cmd");
            #[cfg(windows)]
            command.args(["/D", "/C", "ping 127.0.0.1 -n 20 > nul"]);
            #[cfg(unix)]
            let mut command = silent_command("sh");
            #[cfg(unix)]
            command.args([
                "-c",
                r#"sh -c 'sleep 30 & echo $! > "$1"; wait' child "$1" & wait"#,
                "leader",
                name,
            ]);
            configure_managed_command(&mut command, &path);
            let resolved = ResolvedCommand {
                command_id: name.into(),
                command_name: name.into(),
                executor: "fixture".into(),
                program: command.get_program().into(),
                args: Vec::new(),
                working_directory: dir.path().to_owned(),
                environment: HashMap::new(),
                command_preview: name.into(),
                config_revision: "fixture".into(),
            };
            let child = spawn_resolved_process(
                &state,
                path.clone(),
                "fixture".into(),
                resolved,
                command,
                None,
            )
            .unwrap();
            pids.push(child.pid);
            #[cfg(unix)]
            {
                // Prove the grandchild exists before requesting a stop.
                let ready = dir.path().join(name);
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                loop {
                    if let Some(pid) = std::fs::read_to_string(&ready)
                        .ok()
                        .and_then(|s| s.trim().parse::<u32>().ok())
                    {
                        pids.push(pid);
                        break;
                    }
                    assert!(std::time::Instant::now() < deadline, "grandchild not ready");
                    thread::sleep(Duration::from_millis(10));
                }
            }
        }
        let ids = update::services(&state)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 2);
        assert!(update::stop_for_update(&state, &ids[..1]).is_err());
        assert!(pids.iter().all(|pid| pid_is_alive(*pid)));
        state
            .processes
            .lock()
            .unwrap()
            .get_mut(&ids[0])
            .unwrap()
            .meta
            .pid = 0;
        assert!(update::stop_for_update(&state, &ids).is_err());
        let mut registry = state.processes.lock().unwrap();
        let remaining = registry.get_mut(&ids[0]).unwrap();
        remaining.meta.pid = remaining.child.lock().unwrap().id();
        drop(registry);
        let ids = update::services(&state)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect::<Vec<_>>();
        let hold = update::stop_for_update(&state, &ids).unwrap();
        assert!(pids.iter().all(|pid| !pid_is_alive(*pid)));
        assert!(update::services(&state).unwrap().is_empty());
        assert!(state.reserve_start("fixture", "pending").is_err());
        drop(hold);
        assert!(state.reserve_start("fixture", "retry").is_ok());
    }

    #[test]
    fn detects_changes_when_a_full_ring_has_the_same_count_and_timestamps() {
        let mut logs: VecDeque<_> = (0..LOG_LIMIT).map(|_| ProjectProcessLogLine {
            stream: "stdout".into(), text: "initial".into(), timestamp: 1,
        }).collect();
        let initial = log_revision(&logs);
        assert_eq!(initial, log_revision(&logs.clone()));
        logs.pop_front();
        logs.push_back(ProjectProcessLogLine { stream: "stdout".into(), text: "new output".into(), timestamp: 1 });
        assert_eq!(logs.len(), LOG_LIMIT);
        assert_ne!(initial, log_revision(&logs));
    }
}
