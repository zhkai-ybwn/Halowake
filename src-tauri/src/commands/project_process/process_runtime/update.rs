//! Updates use a one-shot resource in the requesting webview. The renderer never
//! supplies installer bytes or chooses the executable to run.
use super::launch::{UpdateHold, UPDATE_BUSY};
use super::{process_status, stop_registered, ProjectProcessState};
use serde::Serialize;
use std::{
    process::Child,
    sync::Arc,
    time::Duration,
};
use tauri::{ipc::Channel, Manager, Resource, Webview};
use tauri_plugin_updater::Update;

const CHANGED: &str = "UPDATE_CHANGED: 服务状态已变化，请重新下载并确认。";
const CHILDREN: &str = "UPDATE_CHILDREN: 未能确认全部受管子进程已退出，已取消安装。";
const TIMEOUT: &str = "UPDATE_TIMEOUT: 停止服务超时，已取消安装。请检查仍在运行的服务。";

#[derive(Default)]
pub(super) struct TreeMembership {
    #[cfg(windows)]
    unassigned: std::sync::atomic::AtomicBool,
    #[cfg(unix)]
    groups: std::sync::Mutex<std::collections::HashSet<u32>>,
}

pub(super) fn register(state: &ProjectProcessState, child: &Child) {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        if !state
            .job_handle
            .as_ref()
            .is_some_and(|job| job.assign_process(child.as_raw_handle()))
        {
            state
                .trees
                .unassigned
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }
    #[cfg(unix)]
    if let Ok(mut groups) = state.trees.groups.lock() {
        groups.insert(child.id());
    }
}

#[cfg(windows)]
fn has_children(state: &ProjectProcessState) -> Result<bool, String> {
    use std::os::windows::io::RawHandle;
    if state
        .trees
        .unassigned
        .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(CHILDREN.into());
    }
    let Some(job) = &state.job_handle else {
        return Ok(false);
    };
    #[repr(C)]
    #[derive(Default)]
    struct Accounting {
        times: [i64; 4],
        page_faults: u32,
        total: u32,
        active: u32,
        terminated: u32,
    }
    extern "system" {
        fn QueryInformationJobObject(
            job: RawHandle,
            class: i32,
            info: *mut std::ffi::c_void,
            length: u32,
            written: *mut u32,
        ) -> i32;
    }
    let mut info = Accounting::default();
    // JobObjectBasicAccountingInformation includes descendants still in the job.
    let ok = unsafe {
        QueryInformationJobObject(
            job.handle,
            1,
            std::ptr::addr_of_mut!(info).cast(),
            std::mem::size_of::<Accounting>() as u32,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(CHILDREN.into());
    }
    Ok(info.active != 0)
}

#[cfg(unix)]
fn has_children(state: &ProjectProcessState) -> Result<bool, String> {
    let mut groups = state.trees.groups.lock().map_err(|_| CHILDREN)?;
    // Probe only. Never signal a group after its original leader may have exited.
    groups.retain(|pid| unsafe { libc::kill(-(*pid as i32), 0) == 0 }
        || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH));
    Ok(!groups.is_empty())
}

#[derive(Serialize, Clone)]
pub(super) struct Service {
    pub(super) id: String,
    project: String,
    command: String,
    pid: u32,
}

pub(super) fn services(state: &ProjectProcessState) -> Result<Vec<Service>, String> {
    let processes = state.processes.lock().map_err(|_| UPDATE_BUSY)?;
    let mut result = Vec::new();
    for process in processes.values() {
        let status = process_status(process);
        if status.state == "unknown" {
            return Err(CHANGED.into());
        }
        if status.state != "running" {
            continue;
        }
        let meta = &process.meta;
        result.push(Service {
            id: meta.id.clone(),
            project: meta.project_name.clone(),
            command: meta
                .command_name
                .clone()
                .unwrap_or_else(|| meta.script_name.clone()),
            pid: meta.pid,
        });
    }
    result.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(result)
}

pub(super) fn stop_for_update(
    state: &ProjectProcessState,
    confirmed: &[String],
) -> Result<UpdateHold, String> {
    let hold = state.launches.begin_update()?;
    if services(state)?.iter().map(|s| &s.id).ne(confirmed.iter()) {
        return Err(CHANGED.into());
    }
    stop_registered(state)?;
    for _ in 0..20 {
        if !has_children(state)? && services(state)?.is_empty() {
            return Ok(hold);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(CHILDREN.into())
}

pub(super) async fn guarded_install(
    limit: Duration,
    stop: impl FnOnce() -> Result<UpdateHold, String> + Send + 'static,
    install: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    // A timed-out worker can only finish stopping. It never owns the installer.
    // Dropping its result releases the launch lock when it actually returns.
    let deadline = std::time::Instant::now() + limit;
    let stopping = tokio::task::spawn_blocking(move || {
        if std::time::Instant::now() >= deadline {
            return Err(TIMEOUT.into());
        }
        stop()
    });
    let hold = tokio::time::timeout(limit, stopping)
        .await
        .map_err(|_| TIMEOUT)?
        .map_err(|_| UPDATE_BUSY)??;
    if std::time::Instant::now() >= deadline {
        return Err(TIMEOUT.into());
    }
    tokio::task::spawn_blocking(move || {
        install()?;
        // After replacement keep launches blocked until the new process starts.
        hold.installed();
        Ok(())
    })
    .await
    .map_err(|_| "UPDATE_INSTALL_FAILED: 安装任务异常结束。")?
}

#[derive(Clone, Serialize)]
pub struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

struct Verified {
    update: Arc<Update>,
    bytes: Vec<u8>,
    services: Vec<String>,
}
impl Resource for Verified {}

#[derive(Serialize)]
pub struct Preview {
    rid: u32,
    services: Vec<Service>,
}

#[tauri::command]
pub async fn download_project_update(
    webview: Webview,
    rid: u32,
    progress: Channel<Progress>,
) -> Result<Preview, String> {
    let update = webview
        .resources_table()
        .get::<Update>(rid)
        .map_err(|_| CHANGED)?;
    let mut downloaded = 0;
    // The updater verifies the selected bytes and signed version before returning.
    let bytes = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                let _ = progress.send(Progress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    let services = services(&webview.state::<ProjectProcessState>())?;
    let rid = webview.resources_table().add(Verified {
        update,
        bytes,
        services: services.iter().map(|s| s.id.clone()).collect(),
    });
    Ok(Preview { rid, services })
}

#[tauri::command]
pub fn discard_project_update(webview: Webview, rid: u32) -> Result<(), String> {
    webview
        .resources_table()
        .take::<Verified>(rid)
        .map_err(|_| CHANGED)?;
    Ok(())
}

#[tauri::command]
pub async fn install_project_update(
    webview: Webview,
    rid: u32,
    confirmed: Vec<String>,
    saved: bool,
) -> Result<(), String> {
    let verified = webview
        .resources_table()
        .take::<Verified>(rid)
        .map_err(|_| CHANGED)?;
    if !saved || verified.services != confirmed {
        return Err(CHANGED.into());
    }
    guarded_install(
        Duration::from_secs(30),
        move || stop_for_update(&webview.state::<ProjectProcessState>(), &confirmed),
        move || {
            verified
                .update
                .install(&verified.bytes)
                .map_err(|err| format!("UPDATE_INSTALL_FAILED: {err}"))
        },
    )
    .await
}
