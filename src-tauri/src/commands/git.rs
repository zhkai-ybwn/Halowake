use crate::ai::ollama;
use crate::ai::qwencloud;
use crate::git::models::{
    AiModelConfig, AiProviderType, GitAiAnalysis, GitAiPayload, GitCommitPayload, GitCommitResult,
    GitCommitPromptPayload, GitCommitPromptPreview, GitFileDiffPayload, GitFileDiffResponse,
    GitCommandResult, GitCommitDetail, GitCommitDetailPayload, GitCommitFileDiffPayload,
    GitBranch, GitBranchPayload, GitBranchUpstreamPayload, GitClonePayload, GitCommitFileDiffResponse,
    GitConfigureRemotePayload, GitRemoteBranchCheckoutPayload,
    GitFileActionPayload, GitFilesActionPayload,
    GitLogEntry, GitLogPayload, GitMergePayload, GitPromptAiPayload, GitPullPayload, GitPushPayload, GitRebasePayload, GitRepoPayload,
    GitRepairUpstreamPayload, GitSnapshot, GitSyncStatus,
};
use crate::git::prompt::{build_analysis_prompt, build_selected_commit_prompt};
use crate::git::profile::{self, GitProjectProfileFile};
use crate::git::runner;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use super::read_windows::{ReadWindows, Mode, Target};
use crate::storage::AppDatabase;

static AI_GENERATION_TASKS: OnceLock<Mutex<HashMap<String, tokio::task::AbortHandle>>> = OnceLock::new();

fn ai_generation_tasks() -> &'static Mutex<HashMap<String, tokio::task::AbortHandle>> {
    AI_GENERATION_TASKS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveGitProjectProfilePayload {
    pub repo_path: String,
    pub content: String,
}

#[tauri::command]
pub async fn load_git_snapshot(
    repo_path: String,
    defer_stats: Option<bool>,
    defer_details: Option<bool>,
) -> Result<GitSnapshot, String> {
    run_git_task("加载仓库状态", move || {
        let include_stats = !defer_stats.unwrap_or_default();
        if defer_details.unwrap_or_default() {
            runner::load_git_snapshot_with_details(&repo_path, include_stats, false)
        } else {
            runner::load_git_snapshot(&repo_path, include_stats)
        }
    }).await
}

#[tauri::command]
pub async fn load_git_file_stats(
    repo_path: String,
    worktree_paths: Option<Vec<String>>,
) -> Result<Vec<crate::git::models::GitFileStat>, String> {
    run_git_task("加载文件行数统计", move || {
        let paths = worktree_paths.as_ref().map(|paths| paths.iter().map(String::as_str).collect::<Vec<_>>());
        runner::load_file_stats_for_paths(&repo_path, paths.as_deref())
    }).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelGitAiPayload {
    pub request_id: String,
}

#[tauri::command]
pub async fn load_git_file_diff(window: WebviewWindow, payload: GitFileDiffPayload) -> Result<GitFileDiffResponse, String> {
    window.state::<ReadWindows>().check(window.label(), &Target::WorkingTree {
        repo_path: payload.repo_path.clone(), file_path: payload.file_path.clone(),
        mode: if payload.staged { Mode::Staged } else { Mode::Unstaged },
    })?;
    run_git_task("加载文件 Diff", move || {
        runner::load_file_diff(
            &payload.repo_path,
            &payload.file_path,
            payload.staged,
            payload.full_context.unwrap_or(false),
        )
    })
    .await
}

#[tauri::command]
pub async fn load_git_file_head_diff(window: WebviewWindow, payload: GitFileActionPayload) -> Result<GitFileDiffResponse, String> {
    window.state::<ReadWindows>().check(window.label(), &Target::WorkingTree {
        repo_path: payload.repo_path.clone(), file_path: payload.file_path.clone(),
        mode: Mode::Head,
    })?;
    run_git_task("加载文件上一版本 Diff", move || runner::load_file_head_diff(&payload)).await
}

#[tauri::command]
pub async fn commit_git_changes(app: AppHandle, payload: GitCommitPayload) -> Result<GitCommitResult, String> {
    run_git_task("提交变更", move || {
        runner::commit_changes_with_progress(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn push_git_changes(app: AppHandle, payload: GitPushPayload) -> Result<GitCommandResult, String> {
    run_git_task("推送变更", move || {
        runner::push_changes_with_progress(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn pull_git_changes(app: AppHandle, payload: GitPullPayload) -> Result<GitCommandResult, String> {
    run_git_task("拉取变更", move || {
        runner::pull_changes_with_progress(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn rebase_git_changes(app: AppHandle, payload: GitRebasePayload) -> Result<GitCommandResult, String> {
    run_git_task("Rebase 变更", move || {
        runner::rebase_changes_with_progress(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn fetch_git_changes(app: AppHandle, payload: GitRepoPayload) -> Result<GitCommandResult, String> {
    run_git_task("Fetch 远端变更", move || {
        runner::fetch_changes_with_progress(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn sync_git_status(payload: GitRepoPayload) -> Result<GitSyncStatus, String> {
    run_git_task("检查远端同步状态", move || runner::sync_status(&payload)).await
}

#[tauri::command]
pub async fn configure_git_origin(payload: GitConfigureRemotePayload) -> Result<GitCommandResult, String> {
    run_git_task("配置远端", move || runner::configure_origin_remote(&payload)).await
}

#[tauri::command]
pub async fn repair_git_upstream(payload: GitRepairUpstreamPayload) -> Result<GitCommandResult, String> {
    run_git_task("修复 upstream", move || runner::repair_upstream(&payload)).await
}

#[tauri::command]
pub async fn open_git_file_external(payload: GitFileActionPayload) -> Result<GitCommandResult, String> {
    run_git_task("打开外部编辑器", move || runner::open_file_external(&payload)).await
}

#[tauri::command]
pub async fn mark_git_files_resolved(payload: GitFilesActionPayload) -> Result<GitCommandResult, String> {
    run_git_task("标记冲突已解决", move || runner::mark_files_resolved(&payload)).await
}

#[tauri::command]
pub async fn revert_git_file(payload: GitFileActionPayload) -> Result<GitCommandResult, String> {
    run_git_task("回退文件变更", move || runner::revert_file(&payload)).await
}

#[tauri::command]
pub async fn stage_git_files(payload: GitFilesActionPayload) -> Result<GitCommandResult, String> {
    run_git_task("暂存文件", move || runner::stage_files(&payload)).await
}

#[tauri::command]
pub async fn unstage_git_files(payload: GitFilesActionPayload) -> Result<GitCommandResult, String> {
    run_git_task("取消暂存文件", move || runner::unstage_files(&payload)).await
}

#[tauri::command]
pub async fn load_git_branches(repo_path: String) -> Result<Vec<GitBranch>, String> {
    run_git_task("加载分支", move || runner::load_branches(&repo_path)).await
}

#[tauri::command]
pub async fn create_git_branch(app: AppHandle, payload: GitBranchPayload) -> Result<GitCommandResult, String> {
    run_git_task("创建并切换分支", move || {
        runner::create_branch(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn switch_git_branch(app: AppHandle, payload: GitBranchPayload) -> Result<GitCommandResult, String> {
    run_git_task("切换分支", move || {
        runner::switch_branch(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn checkout_git_remote_branch(app: AppHandle, payload: GitRemoteBranchCheckoutPayload) -> Result<GitCommandResult, String> {
    run_git_task("检出远端分支", move || {
        runner::checkout_remote_branch(&payload, |event| {
            let _ = app.emit("git-command-progress", event);
        })
    })
    .await
}

#[tauri::command]
pub async fn merge_git_branch(payload: GitMergePayload) -> Result<GitCommandResult, String> {
    run_git_task("合并分支", move || runner::merge_branch(&payload)).await
}

#[tauri::command]
pub async fn delete_git_branch(payload: GitBranchPayload) -> Result<GitCommandResult, String> {
    run_git_task("删除分支", move || runner::delete_branch(&payload)).await
}

#[tauri::command]
pub async fn set_git_branch_upstream(payload: GitBranchUpstreamPayload) -> Result<GitCommandResult, String> {
    run_git_task("设置分支上游", move || runner::set_branch_upstream(&payload)).await
}

#[tauri::command]
pub async fn init_git_repository(repo_path: String) -> Result<GitCommandResult, String> {
    run_git_task("初始化仓库", move || runner::init_repository(&repo_path)).await
}

#[tauri::command]
pub async fn clone_git_repository(payload: GitClonePayload) -> Result<GitCommandResult, String> {
    run_git_task("克隆仓库", move || runner::clone_repository(&payload)).await
}

#[tauri::command]
pub async fn abort_git_merge(payload: GitRepoPayload) -> Result<GitCommandResult, String> {
    run_git_task("中止 merge", move || runner::abort_merge(&payload)).await
}

#[tauri::command]
pub async fn continue_git_merge(payload: GitRepoPayload) -> Result<GitCommandResult, String> {
    run_git_task("继续 merge", move || runner::continue_merge(&payload)).await
}

#[tauri::command]
pub async fn continue_git_rebase(payload: GitRepoPayload) -> Result<GitCommandResult, String> {
    run_git_task("继续 rebase", move || runner::continue_rebase(&payload)).await
}

#[tauri::command]
pub async fn abort_git_rebase(payload: GitRepoPayload) -> Result<GitCommandResult, String> {
    run_git_task("中止 rebase", move || runner::abort_rebase(&payload)).await
}

#[tauri::command]
pub async fn load_git_log(window: WebviewWindow, payload: GitLogPayload) -> Result<Vec<GitLogEntry>, String> {
    let scopes = window.state::<ReadWindows>();
    let ticket = scopes.log_ticket(window.label(), &payload.repo_path, payload.file_path.as_deref())?;
    let entries = run_git_task("加载 Git Log", move || runner::load_git_log(&payload)).await?;
    scopes.record_log(&ticket, entries.iter().map(|entry| entry.hash.clone()))?;
    Ok(entries)
}

#[tauri::command]
pub async fn load_git_commit_detail(window: WebviewWindow, payload: GitCommitDetailPayload) -> Result<GitCommitDetail, String> {
    let scopes = window.state::<ReadWindows>();
    let ticket = scopes.detail_ticket(window.label(), &payload.repo_path, &payload.hash)?;
    let mut detail = run_git_task("加载提交明细", move || runner::load_git_commit_detail(&payload)).await?;
    if let Some(Target::Log { file_path, .. }) = ticket.as_deref() {
        if !file_path.is_empty() {
            detail.changed_files.retain(|file| file.path == *file_path);
        }
    }
    scopes.record_detail(&ticket, &detail.hash, detail.changed_files.iter().map(|file| file.path.clone()))?;
    Ok(detail)
}

#[tauri::command]
pub async fn load_git_commit_file_diff(window: WebviewWindow, payload: GitCommitFileDiffPayload) -> Result<GitCommitFileDiffResponse, String> {
    window.state::<ReadWindows>().check(window.label(), &Target::Commit {
        repo_path: payload.repo_path.clone(), file_path: payload.file_path.clone(),
        hash: payload.hash.clone(),
    })?;
    run_git_task("加载提交文件 Diff", move || runner::load_git_commit_file_diff(&payload)).await
}

#[tauri::command]
pub async fn ensure_git_project_profile(repo_path: String) -> Result<GitProjectProfileFile, String> {
    run_git_task("初始化 Git 项目配置", move || profile::ensure_project_profile(&repo_path)).await
}

#[tauri::command]
pub fn load_git_project_profile(repo_path: String) -> Result<GitProjectProfileFile, String> {
    profile::load_project_profile(&repo_path)
}

#[tauri::command]
pub fn save_git_project_profile(payload: SaveGitProjectProfilePayload) -> Result<GitProjectProfileFile, String> {
    profile::save_project_profile(&payload.repo_path, &payload.content)
}

#[tauri::command]
pub async fn build_git_commit_prompt(payload: GitCommitPromptPayload) -> Result<GitCommitPromptPreview, String> {
    let language = payload.language.unwrap_or_else(|| "en".to_string());
    tokio::task::spawn_blocking(move || {
        build_selected_commit_prompt(&payload.repo_path, &payload.branch, &payload.selected_files, &language)
    })
    .await
    .map_err(|e| format!("构建 Commit Prompt 任务失败: {}", e))?
}

#[tauri::command]
pub async fn generate_git_ai_analysis(database: tauri::State<'_, AppDatabase>, payload: GitAiPayload) -> Result<GitAiAnalysis, String> {
    let prompt = build_analysis_prompt(&payload);
    let model = super::ai_settings::resolve_model(&database, payload.model)?;
    call_ai_with_prompt(&model, &prompt).await
}

#[tauri::command]
pub async fn generate_git_ai_analysis_from_prompt(database: tauri::State<'_, AppDatabase>, payload: GitPromptAiPayload) -> Result<GitAiAnalysis, String> {
    let request_id = payload.request_id;
    let model = super::ai_settings::resolve_model(&database, payload.model)?;
    let task = tokio::spawn(async move { call_ai_with_prompt(&model, &payload.prompt).await });
    ai_generation_tasks()
        .lock()
        .map_err(|_| "AI 生成任务状态不可用".to_string())?
        .insert(request_id.clone(), task.abort_handle());

    let result = match task.await {
        Ok(result) => result,
        Err(error) if error.is_cancelled() => Err("AI_GENERATION_CANCELLED".to_string()),
        Err(error) => Err(format!("AI 生成任务异常: {}", error)),
    };
    if let Ok(mut tasks) = ai_generation_tasks().lock() {
        tasks.remove(&request_id);
    }
    result
}

#[tauri::command]
pub fn cancel_git_ai_analysis(payload: CancelGitAiPayload) -> Result<bool, String> {
    let task = ai_generation_tasks()
        .lock()
        .map_err(|_| "AI 生成任务状态不可用".to_string())?
        .remove(&payload.request_id);
    if let Some(task) = task {
        task.abort();
        return Ok(true);
    }
    Ok(false)
}

async fn call_ai_with_prompt(model: &AiModelConfig, prompt: &str) -> Result<GitAiAnalysis, String> {
    match model.provider {
        AiProviderType::Ollama => ollama::call_ollama_generate(model, prompt).await,
        AiProviderType::OpenaiCompatible => {
            qwencloud::call_openai_compatible_generate(model, prompt).await
        }
    }
}

async fn run_git_task<T, F>(task_name: &str, task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|e| format!("{}任务异常: {}", task_name, e))?
}

#[tauri::command]
pub async fn test_ai_model_connection(database: tauri::State<'_, AppDatabase>, model: AiModelConfig) -> Result<String, String> {
    let model = super::ai_settings::resolve_model(&database, model)?;

    let client = crate::ai::model_client(20)?;

    let response = match model.provider {
        AiProviderType::Ollama => {
            client
                .get(crate::ai::model_endpoint(&model.base_url, "api/tags")?)
                .send()
                .await
        }
        AiProviderType::OpenaiCompatible => {
            let base_url = model.base_url.trim().trim_end_matches('/');
            let mut url = crate::ai::model_endpoint(base_url, "models")?;
            if qwencloud::is_official_openai_endpoint(base_url) {
                let model_id = model.model.trim();
                if model_id.is_empty() {
                    return Err("OpenAI model ID is required".to_string());
                }
                url.path_segments_mut()
                    .map_err(|_| "Invalid OpenAI models URL".to_string())?
                    .push(model_id);
            }
            let mut request = client.get(url);
            if let Some(api_key) = model.api_key.as_ref().map(|key| key.trim()).filter(|key| !key.is_empty()) {
                request = request.header("Authorization", format!("Bearer {}", api_key));
            }
            request.send().await
        }
    }
    .map_err(|e| crate::ai::model_request_error("connection test", &e))?;

    if !response.status().is_success() {
        let status = response.status();
        return Err(format!("Connection failed with status {status}"));
    }

    Ok(format!("{} connected", model.name))
}

#[tauri::command]
pub async fn load_git_commit_history(
    database: tauri::State<'_, crate::storage::AppDatabase>,
    repo_path: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<crate::storage::history_repository::GitCommitHistoryRecord>, String> {
    let repo_path = repo_path.filter(|p| !p.trim().is_empty());
    let limit = limit.unwrap_or(20);
    crate::storage::history_repository::list_git_commit_history_entries(&database, repo_path.as_deref(), limit)
}

#[tauri::command]
pub async fn save_git_commit_history(
    database: tauri::State<'_, crate::storage::AppDatabase>,
    entry: crate::storage::history_repository::GitCommitHistoryRecord,
) -> Result<(), String> {
    crate::storage::history_repository::save_git_commit_history_entry(&database, &entry)
}

#[tauri::command]
pub async fn clear_git_commit_history(
    database: tauri::State<'_, crate::storage::AppDatabase>,
    repo_path: Option<String>,
) -> Result<(), String> {
    let repo_path = repo_path.filter(|p| !p.trim().is_empty());
    crate::storage::history_repository::clear_git_commit_history_entries(&database, repo_path.as_deref())
}
