//! Resolve and stage the selected paths in the private index. The index journal
//! and recovery logic stay in `selection`.
use super::process::{emit_manual_git_progress, git_command, run_git_pathspec_in, run_git_raw};
use super::{diff, normalize_candidate_path, process, selection};
use crate::git::models::{
    GitCommandProgressEvent, GitCommandResult, GitCommitPayload, GitCommitResult,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

enum IndexAction {
    Add,
    UpdateTracked,
    Remove,
}

struct SelectedCommitFile {
    path: String,
    action: IndexAction,
}

fn validate_selected_files(payload: &GitCommitPayload) -> Result<Vec<SelectedCommitFile>, String> {
    let repo_path = &payload.repo_path;
    let paths = &payload.selected_files;
    if paths.iter().any(|path| path.trim().is_empty()) {
        return Err("选中文件路径为空，请刷新仓库状态后重新勾选文件。".to_string());
    }
    // Resolve operation types against Git, never a caller-supplied source path.
    let status = diff::tracked_status(repo_path)?;
    let by_path: HashMap<_, _> = status
        .iter()
        .map(|entry| (Path::new(&entry.path), entry))
        .collect();
    let tracked_raw = run_git_raw(repo_path, &["ls-files", "--cached", "-z"])?;
    let tracked: HashSet<_> = tracked_raw.split_terminator('\0').map(Path::new).collect();
    let mut selected = Vec::with_capacity(paths.len());
    for path in paths {
        let canonical = normalize_candidate_path(Path::new(path));
        let entry = by_path.get(canonical.as_path());
        let staged_deletion = entry.is_some_and(|file| file.x == "D");
        let exists = Path::new(repo_path)
            .join(path)
            .try_exists()
            .map_err(|e| format!("无法检查选中的文件 {path}: {e}"))?;
        if !exists && !tracked.contains(canonical.as_path()) && !staged_deletion {
            return Err(format!(
                "选中文件在当前仓库中不存在，也不是已跟踪文件: {path}"
            ));
        }
        if staged_deletion && exists && !payload.confirmed_deletions.contains(path) {
            return Err(format!(
                "{path} 仍存在于工作区，请单独确认停止跟踪后再提交。"
            ));
        }
        if payload.confirmed_deletions.contains(path) && !staged_deletion && exists {
            return Err(format!("{path} 的删除状态已改变，请刷新后重新确认。"));
        }
        // An ignore rule never requests removal. Git add itself rejects ignored,
        // untracked files. A move removes the old entry, a copy never does.
        let update_tracked = tracked.contains(canonical.as_path())
            && !entry.is_some_and(|file| matches!(file.x.as_str(), "A" | "R" | "C"));
        let action = if staged_deletion {
            IndexAction::Remove
        } else if update_tracked {
            IndexAction::UpdateTracked
        } else {
            IndexAction::Add
        };
        selected.push(SelectedCommitFile {
            path: path.clone(),
            action,
        });
        if let Some(file) = entry.filter(|file| file.change_type == "renamed") {
            let original = file
                .original_path
                .as_ref()
                .ok_or("重命名缺少原路径，请刷新后重试。")?;
            selected.push(SelectedCommitFile {
                path: original.clone(),
                action: IndexAction::Remove,
            });
        }
    }
    Ok(selected)
}

fn stage_selected_files_for_commit(
    repo_path: &str,
    index: &Path,
    selected_files: &[SelectedCommitFile],
) -> Result<Vec<GitCommandResult>, String> {
    let command = || {
        let mut cmd = git_command(repo_path);
        cmd.env("GIT_INDEX_FILE", index);
        cmd
    };
    let mut updates = Vec::new();
    let mut additions = Vec::new();
    let mut removals = Vec::new();
    for file in selected_files {
        let group = match file.action {
            IndexAction::Add => &mut additions,
            IndexAction::UpdateTracked => &mut updates,
            IndexAction::Remove => &mut removals,
        };
        group.push(file.path.as_str());
    }

    let mut results = Vec::with_capacity(3);
    if !updates.is_empty() {
        results.push(run_git_pathspec_in(command(), &["add", "-u"], updates)?);
    }
    if !additions.is_empty() {
        results.push(run_git_pathspec_in(command(), &["add"], additions)?);
    }
    if !removals.is_empty() {
        results.push(run_git_pathspec_in(
            command(),
            &["rm", "--cached"],
            removals,
        )?);
    }
    Ok(results)
}

fn staged_changes(
    repo_path: &str,
    index: Option<&Path>,
) -> Result<HashMap<String, String>, String> {
    // With renames disabled, each raw record is metadata (modes, full object
    // IDs and status) followed by one literal path. Both are NUL-terminated.
    let args = [
        "diff",
        "--cached",
        "--raw",
        "--no-abbrev",
        "--no-renames",
        "-z",
        "--no-ext-diff",
        "--no-textconv",
        "--ignore-submodules=none",
        "--",
    ];
    let raw = match index {
        Some(index) => selection::raw_in(repo_path, index, &args)?,
        None => run_git_raw(repo_path, &args)?,
    };
    let mut fields = raw.split_terminator('\0');
    let mut changes = HashMap::new();
    while let Some(entry) = fields.next() {
        let path = fields.next().ok_or("无法核对 Git 暂存内容，已取消提交。")?;
        changes.insert(path.to_owned(), entry.to_owned());
    }
    Ok(changes)
}

fn check_staged_versions(
    selected: &[SelectedCommitFile],
    original: &HashMap<String, String>,
    prepared: &HashMap<String, String>,
) -> Result<(), String> {
    if original.is_empty() {
        return Ok(());
    }
    let selected_paths: HashSet<_> = selected
        .iter()
        .map(|file| normalize_candidate_path(Path::new(&file.path)))
        .collect();
    let mut conflicts = Vec::new();
    for (path, staged) in original {
        // Git expands pathspecs and applies clean filters. A selected file
        // restored to HEAD disappears from the prepared diff altogether.
        let candidate = prepared.get(path);
        let affected = candidate.is_some()
            || Path::new(path)
                .ancestors()
                .any(|parent| selected_paths.contains(parent));
        if affected && candidate != Some(staged) {
            conflicts.push(path.as_str());
        }
    }
    if conflicts.is_empty() {
        return Ok(());
    }
    conflicts.sort_unstable();
    Err(format!(
        "未提交任何文件。按文件提交会使用工作区版本，以下文件的暂存内容与之不同。\n{}\n请先处理两份改动，或取消勾选这些文件后重试。",
        conflicts.join("\n")
    ))
}

pub fn commit_changes(payload: &GitCommitPayload) -> Result<GitCommitResult, String> {
    commit_changes_with_progress(payload, |_| {})
}

pub fn commit_changes_with_progress<F>(
    payload: &GitCommitPayload,
    mut on_progress: F,
) -> Result<GitCommitResult, String>
where
    F: FnMut(GitCommandProgressEvent),
{
    let title = payload.title.trim();
    let body = payload.body.trim();

    if title.is_empty() {
        return Err("Commit title cannot be empty".to_string());
    }

    if payload.selected_files.is_empty() {
        return Err("No files selected for commit".to_string());
    }

    let repo = &payload.repo_path;
    let file_count = payload.selected_files.len();
    let mut phase = |command: &str, name: &str| {
        emit_manual_git_progress(repo, command, name, None, None, &mut on_progress);
    };
    phase("git status / git ls-files", "Validating files");
    let no_commit = |message: &str| GitCommitResult {
        committed: false,
        output: GitCommandResult {
            command: "git status".to_string(),
            message: message.to_string(),
            stdout: String::new(),
            stderr: String::new(),
            suggestion: None,
        },
    };
    let Some(transaction) = selection::Transaction::begin(repo)? else {
        return Ok(no_commit("上次提交已完成并已同步暂存区，未重复创建提交。"));
    };
    let selected_files = validate_selected_files(payload)?;
    let original_changes = staged_changes(repo, None)?;
    phase("git read-tree", "Preparing index");
    phase("git add", "Staging files");
    let staged = stage_selected_files_for_commit(repo, &transaction.candidate, &selected_files)?;
    phase("git diff --cached --raw", "Checking staged changes");
    let prepared_changes = staged_changes(repo, Some(&transaction.candidate))?;
    check_staged_versions(&selected_files, &original_changes, &prepared_changes)?;
    if prepared_changes.is_empty() {
        diff::refresh_unchanged_index_entries(repo)?;
        phase("git status", "Index synchronized");
        return Ok(no_commit("选中的文件与 HEAD 无代码差异，未创建提交。"));
    }

    phase("git commit", "Committing");
    transaction.record(&prepared_changes.keys().map(String::as_str).collect())?;
    let mut args = vec!["commit", "-m", title];
    if !body.is_empty() {
        args.extend(["-m", body]);
    }
    let command = process::run_git_streaming_in(
        repo,
        &args,
        std::time::Duration::from_secs(600),
        Some(&transaction.candidate),
        &mut on_progress,
    );
    emit_manual_git_progress(
        repo,
        "git reset",
        "Restoring index",
        None,
        None,
        &mut on_progress,
    );
    let mut commit = reconcile_commit(command, transaction.finish())?;
    let mut commands = Vec::new();
    for add in staged {
        commands.push(add.command);
        commit.stdout.push_str(&add.stdout);
        commit.stderr.push_str(&add.stderr);
    }
    commands.push(commit.command);
    commit.command = commands.join("\n");
    emit_manual_git_progress(
        repo,
        "git commit",
        "Completed",
        Some(100),
        Some(format!("{file_count} / {file_count}")),
        &mut on_progress,
    );
    Ok(GitCommitResult {
        committed: true,
        output: commit,
    })
}

fn reconcile_commit(
    command: Result<GitCommandResult, String>,
    published: Result<bool, String>,
) -> Result<GitCommandResult, String> {
    // The ref may already have moved when a hook times out or output capture fails.
    let result = match (command, published) {
        (Ok(output), Ok(true)) => output,
        (Err(error), Ok(false)) => return Err(error),
        (Ok(_), Ok(false)) => return Err("未检测到新提交，请核对 HEAD 与暂存区。".to_string()),
        (Err(error), Ok(true)) => GitCommandResult {
            command: "git commit".into(),
            message: "已核实提交已生成，暂存区已同步，请勿重复提交。".into(),
            stdout: String::new(),
            stderr: error,
            suggestion: None,
        },
        (Err(error), Err(check)) => {
            return Err(format!("{error}\n{check}\n请核对 HEAD，勿重复提交。"))
        }
        (Ok(mut output), Err(check)) => {
            output.suggestion = Some(format!("已创建提交，请勿重复提交。{check}"));
            output
        }
    };
    Ok(result)
}
