#[cfg(test)]
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::git::models::{
    GitClonePayload, GitCommandResult,
    GitFileActionPayload, GitFilesActionPayload,
};

#[cfg(test)]
use crate::git::models::{
    GitCommitPayload, GitBranchKind, GitBranchPayload, GitMergePayload, GitRemoteBranchCheckoutPayload,
    GitRepositoryState, GitSyncRecommendedAction,
};

mod branches;
mod diff;
mod history;
mod process;
mod proxy;
mod selected_commit;
mod selection;
mod sync;

use process::{run_git_capture, run_git_pathspec};
pub use selected_commit::{commit_changes, commit_changes_with_progress};
pub use branches::{
    checkout_remote_branch, configure_origin_remote, create_branch, delete_branch, load_branches,
    repair_upstream, set_branch_upstream, switch_branch,
};
pub(crate) use diff::{load_file_stats_for_paths, load_selected_file_diffs, load_untracked_file_diff};
pub use diff::{
    load_file_diff, load_file_head_diff, load_file_stats, load_git_snapshot,
    load_git_snapshot_with_details, load_git_status, load_selected_file_diff,
};
pub use history::{load_git_commit_detail, load_git_commit_file_diff, load_git_log};
pub use process::{
    kill_process_tree, run_command_with_timeout, run_git, run_git_raw, run_git_with_timeout,
    DEFAULT_GIT_COMMAND_TIMEOUT, DEFAULT_NETWORK_GIT_TIMEOUT,
    GIT_CLONE_TIMEOUT, ProcessJobGuard,
};
pub use sync::{
    abort_merge, abort_rebase, continue_merge, continue_rebase, fetch_changes,
    fetch_changes_with_progress, merge_branch, pull_changes, pull_changes_with_progress,
    push_changes, push_changes_with_progress, rebase_changes, rebase_changes_with_progress,
    sync_status,
};

#[cfg(test)]
use process::{parse_progress_percent, parse_progress_phase, parse_transfer_text};

#[cfg(test)]
use proxy::{
    is_proxy_bypass_host, no_proxy_rule_matches_host, proxy_env_from_windows_proxy_server,
    registry_value, remote_host_from_url,
};

#[cfg(test)]
use history::parse_commit_changed_file;

#[cfg(test)]
use sync::recommended_sync_action;

pub fn open_file_external(payload: &GitFileActionPayload) -> Result<GitCommandResult, String> {
    let file_path = payload.file_path.trim();
    if file_path.is_empty() {
        return Err("文件路径为空，无法打开外部编辑器。".to_string());
    }

    let target_path = Path::new(&payload.repo_path).join(file_path);
    if !target_path.exists() {
        return Err(format!("文件不存在，无法打开外部编辑器: {}", file_path));
    }

    let (program, mut command) = if cfg!(target_os = "windows") {
        ("explorer", Command::new("explorer"))
    } else if cfg!(target_os = "macos") {
        ("open", Command::new("open"))
    } else {
        ("xdg-open", Command::new("xdg-open"))
    };

    command
        .arg(&target_path)
        .spawn()
        .map_err(|e| format!("打开外部编辑器失败 {}: {}", file_path, e))?;

    Ok(GitCommandResult {
        command: format!("{} {}", program, target_path.display()),
        message: format!("已打开外部编辑器: {}", file_path),
        stdout: String::new(),
        stderr: String::new(),
        suggestion: None,
    })
}

pub fn mark_files_resolved(payload: &GitFilesActionPayload) -> Result<GitCommandResult, String> {
    run_file_index_action(
        payload,
        &["add", "-A"],
        "冲突文件已标记为已解决",
        "请选择需要标记为已解决的冲突文件。",
    )
}

pub fn stage_files(payload: &GitFilesActionPayload) -> Result<GitCommandResult, String> {
    run_file_index_action(payload, &["add", "-A"], "已暂存文件", "没有可暂存的文件。")
}

pub fn unstage_files(payload: &GitFilesActionPayload) -> Result<GitCommandResult, String> {
    run_file_index_action(payload, &["restore", "--staged"], "已取消暂存文件", "没有可取消暂存的文件。")
}

fn run_file_index_action(
    payload: &GitFilesActionPayload,
    args: &[&str],
    message: &str,
    empty_message: &str,
) -> Result<GitCommandResult, String> {
    let files: Vec<_> = payload.file_paths.iter().map(String::as_str)
        .filter(|file| !file.trim().is_empty())
        .collect();
    if files.is_empty() {
        return Err(empty_message.to_string());
    }
    let result = run_git_pathspec(&payload.repo_path, args, files)?;
    Ok(GitCommandResult { message: message.to_string(), ..result })
}

pub fn init_repository(repo_path: &str) -> Result<GitCommandResult, String> {
    let result = run_git_capture(repo_path, &["init"])?;
    Ok(GitCommandResult { message: "已初始化 Git 仓库".to_string(), ..result })
}

pub fn clone_repository(payload: &GitClonePayload) -> Result<GitCommandResult, String> {
    let remote_url = payload.remote_url.trim();
    let destination = payload.destination_path.trim();
    if remote_url.is_empty() || destination.is_empty() {
        return Err("仓库地址和目标目录不能为空。".to_string());
    }
    if remote_url.starts_with('-') || destination.starts_with('-') {
        return Err("仓库地址和目标目录不能以连字符开头。".to_string());
    }
    let parent = Path::new(destination)
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| "目标目录无效。".to_string())?;
    let parent_path = parent.to_string_lossy();
    let result = run_git_capture(&parent_path, &["clone", "--", remote_url, destination])?;
    Ok(GitCommandResult { message: format!("已克隆仓库到: {}", destination), ..result })
}

pub fn revert_file(payload: &GitFileActionPayload) -> Result<GitCommandResult, String> {
    let file_path = payload.file_path.trim();
    if file_path.is_empty() {
        return Err("文件路径为空，无法回退。".to_string());
    }

    let status = run_git_raw(&payload.repo_path, &["status", "--porcelain", "--", file_path])?;
    if status.trim().is_empty() {
        return Err(format!("文件没有可回退的变更: {}", file_path));
    }

    let is_untracked = status.lines().any(|line| line.starts_with("??"));
    if is_untracked {
        let target_path = safe_repo_file_path(&payload.repo_path, file_path)?;
        if target_path.is_file() {
            fs::remove_file(&target_path).map_err(|error| format!("删除未跟踪文件失败 {}: {}", file_path, error))?;
        } else if target_path.is_dir() {
            fs::remove_dir_all(&target_path).map_err(|error| format!("删除未跟踪目录失败 {}: {}", file_path, error))?;
        }

        return Ok(GitCommandResult {
            command: format!("delete {}", file_path),
            message: format!("已移除未跟踪文件: {}", file_path),
            stdout: String::new(),
            stderr: String::new(),
            suggestion: None,
        });
    }

    let result = run_git_capture(&payload.repo_path, &["restore", "--staged", "--worktree", "--", file_path])?;
    Ok(GitCommandResult {
        message: format!("已回退文件: {}", file_path),
        ..result
    })
}

fn safe_repo_file_path(repo_path: &str, file_path: &str) -> Result<PathBuf, String> {
    let repo_root = fs::canonicalize(repo_path).map_err(|error| format!("读取仓库路径失败: {}", error))?;
    let target = repo_root.join(file_path);
    let normalized = normalize_candidate_path(&target);
    if !normalized.starts_with(&repo_root) {
        return Err(format!("拒绝回退仓库外文件: {}", file_path));
    }
    Ok(target)
}

fn normalize_candidate_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_repo(name: &str) -> PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("halowake-{}-{}-{}", name, std::process::id(), now));
        fs::create_dir_all(&path).expect("create temp repo");
        path
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dir");
        }
        fs::write(path, content).expect("write test file");
    }

    fn git(repo_path: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(repo_path)
            .stdin(std::process::Stdio::null())
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .expect("run git");

        if !output.status.success() {
            panic!(
                "git {:?} failed\nstdout:\n{}\nstderr:\n{}",
                args,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    fn normalizes_plain_windows_proxy_server() {
        let proxy = proxy_env_from_windows_proxy_server("127.0.0.1:10808").expect("proxy");

        assert_eq!(proxy.http.as_deref(), Some("http://127.0.0.1:10808"));
        assert_eq!(proxy.https.as_deref(), Some("http://127.0.0.1:10808"));
        assert_eq!(proxy.all.as_deref(), Some("http://127.0.0.1:10808"));
    }

    #[test]
    fn parses_split_windows_proxy_server() {
        let proxy = proxy_env_from_windows_proxy_server(
            "http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:7892",
        )
        .expect("proxy");

        assert_eq!(proxy.http.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(proxy.https.as_deref(), Some("http://127.0.0.1:7891"));
        assert_eq!(proxy.all.as_deref(), Some("socks5://127.0.0.1:7892"));
    }

    #[test]
    fn parses_registry_values() {
        let registry_output = r#"
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Internet Settings
    ProxyEnable    REG_DWORD    0x1
    ProxyServer    REG_SZ    127.0.0.1:10808
"#;

        assert_eq!(registry_value(registry_output, "ProxyEnable").as_deref(), Some("0x1"));
        assert_eq!(
            registry_value(registry_output, "ProxyServer").as_deref(),
            Some("127.0.0.1:10808")
        );
    }

    #[test]
    fn parses_git_progress_percent_and_phase() {
        let text = "Receiving objects:  42% (42/100), 1.25 MiB | 512.00 KiB/s\r";

        assert_eq!(parse_progress_phase(text).as_deref(), Some("Receiving objects"));
        assert_eq!(parse_progress_percent(text), Some(42));
    }

    #[test]
    fn parses_git_progress_transfer_text() {
        let text = "Writing objects: 100% (12/12), 2.01 MiB | 1.25 MiB/s, done.\n";

        assert_eq!(
            parse_transfer_text(text).as_deref(),
            Some("2.01 MiB | 1.25 MiB/s")
        );
    }

    #[test]
    fn extracts_remote_hosts() {
        assert_eq!(
            remote_host_from_url("http://192.168.0.127:9980/AMI/frontenddeveloper/ami-simulator.git").as_deref(),
            Some("192.168.0.127")
        );
        assert_eq!(
            remote_host_from_url("https://github.com/zhkai-ybwn/Halowake.git").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            remote_host_from_url("git@github.com:zhkai-ybwn/Halowake.git").as_deref(),
            Some("github.com")
        );
    }

    #[test]
    fn bypasses_private_git_hosts() {
        assert!(is_proxy_bypass_host("192.168.0.127"));
        assert!(is_proxy_bypass_host("172.17.182.113"));
        assert!(is_proxy_bypass_host("10.0.8.12"));
        assert!(is_proxy_bypass_host("localhost"));
        assert!(!is_proxy_bypass_host("github.com"));
    }

    #[test]
    fn matches_no_proxy_rules() {
        assert!(no_proxy_rule_matches_host("*.corp.local", "git.corp.local"));
        assert!(no_proxy_rule_matches_host(".example.com", "git.example.com"));
        assert!(no_proxy_rule_matches_host("192.168.*", "192.168.0.127"));
        assert!(no_proxy_rule_matches_host("<local>", "gitlab"));
        assert!(!no_proxy_rule_matches_host("<local>", "github.com"));
    }

    #[test]
    fn recommends_sync_actions_from_ahead_behind() {
        let mut state = GitRepositoryState {
            has_commits: true,
            remote_name: Some("origin".to_string()),
            remote_url: Some("http://example.test/repo.git".to_string()),
            upstream: Some("origin/main".to_string()),
            upstream_gone: false,
            ahead: 1,
            behind: 0,
            merge_in_progress: false,
            rebase_in_progress: false,
        };
        assert_eq!(recommended_sync_action(&state), GitSyncRecommendedAction::Push);

        state.ahead = 0;
        state.behind = 1;
        assert_eq!(recommended_sync_action(&state), GitSyncRecommendedAction::Pull);

        state.ahead = 1;
        state.behind = 1;
        assert_eq!(
            recommended_sync_action(&state),
            GitSyncRecommendedAction::ResolveDivergence
        );

        state.ahead = 0;
        state.behind = 0;
        assert_eq!(recommended_sync_action(&state), GitSyncRecommendedAction::None);
    }

    #[test]
    fn parses_commit_changed_file_rename() {
        let mut stats = HashMap::new();
        stats.insert("src/new.ts".to_string(), (Some(2), Some(1)));
        let parsed = parse_commit_changed_file("R100\tsrc/old.ts\tsrc/new.ts", &stats).expect("changed file");

        assert_eq!(parsed.status, "R100");
        assert_eq!(parsed.original_path.as_deref(), Some("src/old.ts"));
        assert_eq!(parsed.path, "src/new.ts");
        assert_eq!(parsed.added, Some(2));
        assert_eq!(parsed.removed, Some(1));
    }

    #[test]
    fn selected_commit_uses_literal_chinese_path_with_spaces_from_snapshot() {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init"]);
        git(repo.path(), &["config", "user.name", "Halowake Test"]);
        git(repo.path(), &["config", "user.email", "halowake@example.test"]);
        let file_name = "docs/待确认/AMI 查询与操作反馈优化方案.html";
        write_file(&repo.path().join(file_name), "<p>文档</p>\n");
        let repo_path = repo.path().to_string_lossy();

        let displayed = run_git_raw(&repo_path, &["status", "--porcelain=v1", "--untracked-files=all"])
            .expect("read git status");
        assert_eq!(displayed.trim_end(), format!("?? \"{file_name}\""));

        let snapshot = load_git_snapshot(&repo_path, true).expect("load snapshot");
        assert_eq!(snapshot.status.len(), 1);
        assert_eq!(snapshot.status[0].path, file_name);
        assert_eq!(snapshot.status[0].change_type, "untracked");
        assert!(load_selected_file_diff(&repo_path, &snapshot.status[0].path).unwrap().contains("+<p>文档</p>"));
        commit_changes(&GitCommitPayload {
            repo_path: repo_path.to_string(),
            title: "Add Chinese document".to_string(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: snapshot.status.into_iter().map(|file| file.path).collect(),
        }).expect("commit the path returned by the snapshot");
        let committed = run_git_raw(&repo_path, &["show", "--format=", "--name-only", "-z", "HEAD"]).unwrap();
        assert_eq!(committed, format!("{file_name}\0"));
    }

    #[test]
    fn status_keeps_chinese_paths_readable() {
        let repo = temp_repo("chinese-path");
        git(&repo, &["init"]);
        let file_name = "大屏接口文档-当前实现-2026-07-08.md";
        write_file(&repo.join(file_name), "# 文档\n");

        let status = run_git_raw(&repo.to_string_lossy(), &["status", "--porcelain=v1", "--untracked-files=all"])
            .expect("read git status");

        assert!(status.contains(file_name));
        assert!(!status.contains("\\345"));
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    fn selected_repo() -> (tempfile::TempDir, GitCommitPayload) {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        git(root, &["init"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        git(root, &["config", "core.autocrlf", "false"]);
        write_file(&root.join("old name.ts"), "one\ntwo\nthree\nfour\nfive\nsix\n");
        write_file(&root.join("other.txt"), "control\n");
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "base"]);
        write_file(&root.join("other.txt"), "staged\n");
        git(root, &["add", "other.txt"]);
        write_file(&root.join("other.txt"), "working\n");
        let payload = GitCommitPayload {
            repo_path: root.to_string_lossy().into_owned(),
            title: "selected".into(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: vec!["old name.ts".into()],
        };
        (repo, payload)
    }

    fn assert_control_untouched(path: &str) {
        assert_eq!(run_git(path, &["show", "HEAD:other.txt"]).unwrap(), "control");
        assert_eq!(run_git(path, &["show", ":other.txt"]).unwrap(), "staged");
        assert_eq!(fs::read_to_string(Path::new(path).join("other.txt")).unwrap(), "working\n");
    }

    #[test]
    fn selected_commit_directory_conflict_keeps_staged_blob_and_sibling() {
        let (repo, mut payload) = selected_repo();
        let nested = repo.path().join("folder/staged.txt");
        write_file(&nested, "index only\n");
        git(repo.path(), &["add", "folder/staged.txt"]);
        write_file(&nested, "working only\n");
        write_file(&repo.path().join("folder/sibling.txt"), "next\n");
        payload.selected_files = vec!["folder".into()];

        let head = run_git(&payload.repo_path, &["rev-parse", "HEAD"]).unwrap();
        let error = commit_changes(&payload).unwrap_err();
        assert!(error.contains("folder/staged.txt"));
        assert_eq!(run_git(&payload.repo_path, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(run_git(&payload.repo_path, &["show", ":folder/staged.txt"]).unwrap(), "index only");
        assert!(run_git(&payload.repo_path, &["ls-files", "folder/sibling.txt"]).unwrap().is_empty());
        assert_eq!(fs::read_to_string(nested).unwrap(), "working only\n");
        assert_control_untouched(&payload.repo_path);
    }

    #[test]
    fn commit_preview_uses_only_selected_evidence_and_never_writes_a_debug_copy() {
        let (repo, payload) = selected_repo();
        write_file(&repo.path().join("old name.ts"), "export const selected_marker = true;\n");
        write_file(&repo.path().join("other.txt"), "unselected_marker\n");
        let preview = || crate::git::prompt::build_selected_commit_prompt(
            &payload.repo_path, "main", &payload.selected_files, "en",
        ).unwrap();
        let result = preview();
        assert!(result.prompt.contains("selected_marker"));
        assert!(!result.prompt.contains("unselected_marker") && !result.prompt.contains("other.txt"));
        let debug = repo.path().join(".lumina/commit-prompt-debug.json");
        assert!(!debug.exists());
        write_file(&debug, "pre-existing");
        preview();
        assert_eq!(fs::read_to_string(&debug).unwrap(), "pre-existing");
    }

    #[test]
    fn selected_commit_moves_both_paths_including_edited_renames() {
        for edit in [false, true] {
            let (repo, mut payload) = selected_repo();
            let root = repo.path();
            let new = "子目录/新 文件.ts";
            fs::create_dir(root.join("子目录")).unwrap();
            git(root, &["mv", "old name.ts", new]);
            if edit {
                write_file(&root.join(new), "one\ntwo\nthree\nfour\nfive\nsix\nseven\n");
                git(root, &["add", new]);
            }
            payload.selected_files = vec![new.to_string()];
            let path = &payload.repo_path;
            let preview = load_selected_file_diff(path, new).unwrap();
            let prompt = crate::git::prompt::build_selected_commit_prompt(path, "main", &payload.selected_files, "en").unwrap();
            assert!(prompt.prompt.contains("old name.ts") && prompt.prompt.contains(new) && prompt.prompt.contains("renamed"));
            let staged = run_git(path, &["rev-parse", &format!(":{new}")]).unwrap();
            assert!(commit_changes(&payload).unwrap().committed);
            assert!(run_git(path, &["rev-parse", "--verify", "HEAD:old name.ts"]).is_err());
            assert_eq!(run_git(path, &["rev-parse", &format!("HEAD:{new}")]).unwrap(), staged);
            assert_eq!(run_git(path, &["diff", "--cached", "--name-only"]).unwrap(), "other.txt");
            assert!(preview.contains("rename from old name.ts"), "{preview}");
            assert_control_untouched(path);
        }
    }

    #[test]
    fn selected_commit_copy_keeps_the_original_and_its_unselected_changes() {
        let (repo, mut payload) = selected_repo();
        let root = repo.path();
        git(root, &["config", "status.renames", "copies"]);
        fs::copy(root.join("old name.ts"), root.join("copy.ts")).unwrap();
        write_file(&root.join("old name.ts"), "modified source\n");
        git(root, &["add", "old name.ts", "copy.ts"]);
        let path = &payload.repo_path;
        assert!(load_git_status(path).unwrap().iter().any(|f| f.path == "copy.ts" && f.change_type == "copied"));
        payload.selected_files = vec!["copy.ts".into()];
        assert!(commit_changes(&payload).unwrap().committed);
        assert_eq!(run_git(path, &["show", "HEAD:old name.ts"]).unwrap(), run_git(path, &["show", "HEAD:copy.ts"]).unwrap());
        assert_eq!(run_git(path, &["show", ":old name.ts"]).unwrap(), "modified source");
        assert_control_untouched(path);
    }

    #[test]
    fn selected_commit_supports_staged_and_unstaged_deletion_but_rejects_unknown_paths() {
        for staged in [true, false] {
            let (repo, mut payload) = selected_repo();
            let path = &payload.repo_path;
            fs::remove_file(repo.path().join("old name.ts")).unwrap();
            if staged { git(repo.path(), &["add", "-u", "--", "old name.ts"]); }
            payload.selected_files.push("unknown.txt".into());
            let index = run_git_raw(path, &["ls-files", "--stage", "-z"]).unwrap();
            assert!(commit_changes(&payload).unwrap_err().contains("unknown.txt"));
            assert_eq!(run_git_raw(path, &["ls-files", "--stage", "-z"]).unwrap(), index);
            payload.selected_files.pop();
            assert!(commit_changes(&payload).unwrap().committed);
            assert_eq!(run_git(path, &["ls-tree", "--name-only", "HEAD"]).unwrap(), "other.txt");
            assert_control_untouched(path);
        }
    }

    #[test]
    fn selected_commit_requires_explicit_confirmation_to_stop_tracking_a_live_file() {
        let (repo, mut payload) = selected_repo();
        let path = &payload.repo_path;
        let file = "old name.ts";
        let worktree = fs::read(repo.path().join(file)).unwrap();
        write_file(&repo.path().join(".gitignore"), "old name.ts\n");
        git(repo.path(), &["rm", "--cached", "--", file]);
        let before = run_git_raw(path, &["ls-files", "--stage", "-z"]).unwrap();
        assert!(commit_changes(&payload).is_err());
        assert_eq!(run_git_raw(path, &["ls-files", "--stage", "-z"]).unwrap(), before);
        payload.confirmed_deletions.push(file.into());
        assert!(commit_changes(&payload).unwrap().committed);
        assert!(run_git(path, &["rev-parse", "--verify", "HEAD:old name.ts"]).is_err());
        assert_eq!(fs::read(repo.path().join(file)).unwrap(), worktree);
        assert_control_untouched(path);
    }

    #[test]
    fn selected_commit_stop_tracking_never_previews_a_recreated_local_file_as_an_addition() {
        let (repo, mut payload) = selected_repo();
        let path = &payload.repo_path;
        let file = "old name.ts";
        git(repo.path(), &["rm", "--cached", "--", file]);
        write_file(&repo.path().join(file), "export const local_only_marker = true;\n");
        let preview = crate::git::prompt::build_selected_commit_prompt(
            path, "main", &payload.selected_files, "en",
        ).unwrap();
        assert!(!preview.prompt.contains("local_only_marker"));
        assert!(preview.prompt.contains("[deleted | old name.ts]"));
        let rows: Vec<_> = load_git_status(path).unwrap().into_iter().filter(|f| f.path == file).collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].change_type, "deleted");
        assert!(load_selected_file_diff(path, file).unwrap().contains("deleted file mode"));
        payload.confirmed_deletions.push(file.into());
        assert!(commit_changes(&payload).unwrap().committed);
        assert!(load_git_status(path).unwrap().iter().any(|f| f.path == file && f.change_type == "untracked"));
        assert_control_untouched(path);
    }

    #[test]
    fn selected_commit_does_not_force_add_ignored_untracked_paths() {
        let (repo, mut payload) = selected_repo();
        write_file(&repo.path().join(".gitignore"), "private\n");
        write_file(&repo.path().join("private/new.txt"), "not tracked\n");
        payload.selected_files = vec!["private/new.txt".to_string()];
        let head = run_git(&payload.repo_path, &["rev-parse", "HEAD"]).unwrap();
        assert!(commit_changes(&payload).is_err());
        assert_eq!(run_git(&payload.repo_path, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_control_untouched(&payload.repo_path);
    }

    #[test]
    fn selected_commit_keeps_tracked_files_that_are_now_ignored() {
        let repo = temp_repo("ignored-tracked-file");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);

        let lumina_file = repo.join(".lumina").join("commit-prompt-debug.json");
        write_file(&lumina_file, "{\"version\":1}\n");
        git(&repo, &["add", "--", ".lumina/commit-prompt-debug.json"]);
        git(&repo, &["commit", "-m", "chore: add lumina debug file"]);

        write_file(&repo.join(".gitignore"), ".lumina\n");
        write_file(&lumina_file, "{\"version\":2}\n");

        let result = commit_changes(&GitCommitPayload {
            repo_path: repo.to_string_lossy().to_string(),
            title: "chore: ignore local lumina data".to_string(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: vec![
                ".gitignore".to_string(),
                ".lumina/commit-prompt-debug.json".to_string(),
            ],
        })
        .expect("commit a tracked change even if a new ignore rule matches it");

        assert!(result.committed);
        assert!(!result.output.command.contains("rm --cached"));
        assert!(lumina_file.exists());
        assert_eq!(run_git(&repo.to_string_lossy(), &["show", "HEAD:.lumina/commit-prompt-debug.json"]).unwrap(), "{\"version\":2}");

        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn revert_file_restores_tracked_file() {
        let repo = temp_repo("revert-tracked-file");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("tracked.txt"), "initial\n");
        git(&repo, &["add", "--", "tracked.txt"]);
        git(&repo, &["commit", "-m", "initial"]);

        write_file(&repo.join("tracked.txt"), "changed\n");
        git(&repo, &["add", "--", "tracked.txt"]);
        write_file(&repo.join("tracked.txt"), "changed again\n");

        revert_file(&GitFileActionPayload {
            repo_path: repo.to_string_lossy().to_string(),
            file_path: "tracked.txt".to_string(),
            full_context: None,
        })
        .expect("revert tracked file");

        assert!(run_git(&repo.to_string_lossy(), &["status", "--porcelain"]).unwrap().is_empty());
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn revert_file_removes_untracked_file() {
        let repo = temp_repo("revert-untracked-file");
        git(&repo, &["init"]);
        write_file(&repo.join("new.txt"), "new\n");

        revert_file(&GitFileActionPayload {
            repo_path: repo.to_string_lossy().to_string(),
            file_path: "new.txt".to_string(),
            full_context: None,
        })
        .expect("remove untracked file");

        assert!(!repo.join("new.txt").exists());
        assert!(run_git(&repo.to_string_lossy(), &["status", "--porcelain"]).unwrap().is_empty());
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn selected_commit_preserves_unselected_staged_files() {
        let repo = temp_repo("preserve-index");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("selected.txt"), "initial\n");
        write_file(&repo.join("staged.txt"), "initial\n");
        git(&repo, &["add", "--", "."]);
        git(&repo, &["commit", "-m", "initial"]);

        write_file(&repo.join("selected.txt"), "selected change\n");
        write_file(&repo.join("staged.txt"), "staged change\n");
        git(&repo, &["add", "--", "staged.txt"]);

        commit_changes(&GitCommitPayload {
            repo_path: repo.to_string_lossy().to_string(),
            title: "commit selected file".to_string(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: vec!["selected.txt".to_string()],
        })
        .expect("commit selected file");

        assert_eq!(run_git(&repo.to_string_lossy(), &["diff", "--cached", "--name-only"]).unwrap(), "staged.txt");
        assert!(run_git(&repo.to_string_lossy(), &["status", "--porcelain"]).unwrap().contains("M  staged.txt"));
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    const PARTIAL_FILE: &str = "docs/部分 暂存.txt";

    fn assert_partial_selection_is_preserved(worktree: &str, selection: &[&str]) {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let path = root.to_string_lossy();
        let selected = PARTIAL_FILE;
        git(root, &["init"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        git(root, &["config", "core.autocrlf", "false"]);
        for file in [selected, "sibling.txt", "other.txt"] {
            write_file(&root.join(file), "A\n");
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "base"]);
        write_file(&root.join(selected), "B\n");
        write_file(&root.join("other.txt"), "other staged\n");
        git(root, &["add", "--", selected, "other.txt"]);
        write_file(&root.join(selected), worktree);
        write_file(&root.join("other.txt"), "other working\n");
        write_file(&root.join("sibling.txt"), "D\n");
        let head = run_git(&path, &["rev-parse", "HEAD"]).unwrap();
        let staged = run_git_raw(&path, &["ls-files", "--stage", "-z"]).unwrap();
        let result = commit_changes(&GitCommitPayload {
            repo_path: path.to_string(),
            title: "selected files".into(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: selection.iter().map(|path| path.to_string()).collect(),
        });

        assert_eq!(run_git_raw(&path, &["ls-files", "--stage", "-z"]).unwrap(), staged);
        assert_eq!(run_git(&path, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(fs::read_to_string(root.join(selected)).unwrap(), worktree);
        assert_eq!(fs::read_to_string(root.join("other.txt")).unwrap(), "other working\n");
        assert_eq!(fs::read_to_string(root.join("sibling.txt")).unwrap(), "D\n");
        let error = result.expect_err("partial selections must stop the entire commit");
        assert!(error.contains(selected), "{error}");
    }

    #[test]
    fn selected_commit_preserves_staged_version_when_worktree_matches_head() {
        assert_partial_selection_is_preserved("A\n", &[PARTIAL_FILE]);
    }

    #[test]
    fn selected_commit_stops_mixed_selection_before_losing_staged_version() {
        assert_partial_selection_is_preserved("A\n", &[PARTIAL_FILE, "sibling.txt"]);
    }

    #[test]
    fn selected_commit_preserves_independent_worktree_and_staged_versions() {
        assert_partial_selection_is_preserved("C\n", &[PARTIAL_FILE]);
    }

    #[test]
    fn selected_commit_checks_the_git_path_for_relative_file_selections() {
        assert_partial_selection_is_preserved("C\n", &[&format!("./{PARTIAL_FILE}")]);
    }

    #[test]
    fn selected_commit_preserves_staged_children_absent_from_the_prepared_diff() {
        assert_partial_selection_is_preserved("A\n", &["docs", "sibling.txt"]);
    }

    #[test]
    fn selected_commit_accepts_matching_staged_and_worktree_versions() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        let path = root.to_string_lossy();
        git(root, &["init"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        write_file(&root.join("selected.txt"), "A\n");
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "base"]);
        write_file(&root.join("selected.txt"), "B\n");
        git(root, &["add", "selected.txt"]);
        let staged = run_git(&path, &["rev-parse", ":selected.txt"]).unwrap();
        let result = commit_changes(&GitCommitPayload {
            repo_path: path.to_string(),
            title: "commit B".into(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: vec!["selected.txt".into()],
        }).unwrap();

        assert_eq!(run_git(&path, &["rev-parse", "HEAD:selected.txt"]).unwrap(), staged);
        assert_eq!(run_git(&path, &["rev-parse", ":selected.txt"]).unwrap(), staged);
        assert_eq!(fs::read_to_string(root.join("selected.txt")).unwrap(), "B\n");
        assert_eq!(serde_json::to_value(result).unwrap()["committed"], true);
    }

    #[test]
    fn selected_commit_never_exposes_prepared_index_or_overwrites_concurrent_staging() {
        let (repo, payload) = selected_repo();
        let path = &payload.repo_path;
        write_file(&repo.path().join("old name.ts"), "new\n");
        let original = run_git_raw(path, &["ls-files", "--stage", "-z"]).unwrap();
        let head = run_git(path, &["rev-parse", "HEAD"]).unwrap();
        let mut checked = false;
        let result = commit_changes_with_progress(&payload, |event| {
            if event.phase.as_deref() == Some("Committing") {
                checked = true;
                assert_eq!(run_git_raw(path, &["ls-files", "--stage", "-z"]).unwrap(), original);
                git(repo.path(), &["add", "other.txt"]);
            }
        });
        assert!(checked);
        assert!(result.is_err());
        assert_eq!(run_git(path, &["rev-parse", "HEAD"]).unwrap(), head);
        assert_eq!(run_git(path, &["show", ":other.txt"]).unwrap(), "working");
    }

    #[test]
    fn selected_commit_survives_interruption_before_and_after_git_updates_head() {
        for phase in ["Committing", "Restoring index"] {
            let (repo, payload) = selected_repo();
            let path = &payload.repo_path;
            write_file(&repo.path().join("old name.ts"), "new\n");
            let head = run_git(path, &["rev-parse", "HEAD"]).unwrap();
            let stopped = std::panic::catch_unwind(|| {
                commit_changes_with_progress(&payload, |event| {
                    if event.phase.as_deref() == Some(phase) { panic!("simulated interruption"); }
                })
            });
            assert!(stopped.is_err());
            assert_control_untouched(path);
            let retry = commit_changes(&payload).unwrap();
            assert_eq!(retry.committed, phase == "Committing");
            assert_eq!(run_git(path, &["rev-parse", "HEAD^"]).unwrap(), head);
            assert_eq!(run_git(path, &["show", ":old name.ts"]).unwrap(), "new");
            assert_control_untouched(path);
        }
    }

    #[test]
    fn selected_commit_recovers_after_process_exit_before_index_publication() {
        const FIXTURE: &str = "HALOWAKE_TEST_COMMIT_INTERRUPTION";
        if let Some(root) = std::env::var_os(FIXTURE) {
            let root = PathBuf::from(root);
            assert!(root.starts_with(std::env::temp_dir()));
            assert_eq!(fs::read(root.join(".git/exit-fixture")).unwrap(), b"isolated");
            let payload = GitCommitPayload {
                repo_path: root.to_string_lossy().into_owned(),
                title: "interrupted".into(),
                body: String::new(),
                confirmed_deletions: Vec::new(),
                selected_files: vec!["old name.ts".into()],
            };
            let _ = commit_changes_with_progress(&payload, |event| {
                if event.phase.as_deref() == Some("Restoring index") {
                    // Exit only this disposable test process, without running Drop.
                    std::process::exit(73);
                }
            });
            panic!("the child never reached index publication");
        }
        let (repo, payload) = selected_repo();
        let path = &payload.repo_path;
        write_file(&repo.path().join(".git/exit-fixture"), "isolated");
        write_file(&repo.path().join("old name.ts"), "changed\n");
        let head = run_git(path, &["rev-parse", "HEAD"]).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "git::runner::tests::selected_commit_recovers_after_process_exit_before_index_publication"])
            .env(FIXTURE, repo.path()).output().unwrap();
        assert_eq!(result.status.code(), Some(73), "{}", String::from_utf8_lossy(&result.stdout));
        let marker = repo.path().join(".git/index.halowake-commit.json");
        assert!(marker.is_file());
        assert_control_untouched(path);
        assert_ne!(run_git(path, &["show", ":old name.ts"]).unwrap(), "changed");
        load_git_snapshot(path, false).unwrap();
        assert!(!marker.exists());
        assert_eq!(run_git(path, &["show", ":old name.ts"]).unwrap(), "changed");
        assert!(!commit_changes(&payload).unwrap().committed);
        assert_eq!(run_git(path, &["rev-parse", "HEAD^"]).unwrap(), head);
        assert_control_untouched(path);
    }

    #[test]
    fn selected_commit_rejects_a_second_writer_for_the_same_index() {
        let (repo, payload) = selected_repo();
        write_file(&repo.path().join("old name.ts"), "one writer\n");
        let mut rejected = false;
        let result = commit_changes_with_progress(&payload, |event| {
            if event.phase.as_deref() == Some("Checking staged changes") {
                rejected = commit_changes(&payload).is_err();
            }
        });
        assert!(rejected);
        assert!(result.unwrap().committed);
        assert_control_untouched(&payload.repo_path);
    }

    #[test]
    fn selected_commit_preserves_late_staging_on_selected_and_unselected_paths() {
        for same_file in [true, false] {
            let (repo, payload) = selected_repo();
            let root = repo.path();
            let path = &payload.repo_path;
            write_file(&root.join("old name.ts"), "candidate\n");
            let late = if same_file { "old name.ts" } else { "other.txt" };
            let result = commit_changes_with_progress(&payload, |event| {
                if event.phase.as_deref() == Some("Restoring index") {
                    write_file(&root.join(late), "late\n");
                    git(root, &["add", "--", late]);
                }
            }).unwrap();
            assert!(result.committed);
            assert_eq!(result.output.suggestion.is_some(), same_file);
            assert_eq!(run_git(path, &["show", "HEAD:old name.ts"]).unwrap(), "candidate");
            assert_eq!(run_git(path, &["show", &format!(":{late}")]).unwrap(), "late");
            assert_eq!(run_git(path, &["diff", "--cached", "--name-only"]).unwrap(),
                if same_file { "old name.ts\nother.txt" } else { "other.txt" });
        }
    }

    #[test]
    fn selected_commit_waits_for_slow_commit_hook() {
        let (repo, payload) = selected_repo();
        write_file(&repo.path().join("old name.ts"), "new\n");
        let hook = repo.path().join(".git/hooks/pre-commit");
        write_file(&hook, "#!/bin/sh\nsleep 61\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let start = std::time::Instant::now();
        assert!(commit_changes(&payload).unwrap().committed);
        assert!(start.elapsed() >= std::time::Duration::from_secs(60));
        assert_control_untouched(&payload.repo_path);
    }

    #[test]
    fn selected_commit_first_revision_leaves_other_staged_additions_out() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        git(root, &["init"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        write_file(&root.join("one"), "first\n");
        write_file(&root.join("other"), "unrelated\n");
        git(root, &["add", "other"]);
        let payload = GitCommitPayload {
            repo_path: root.to_string_lossy().into_owned(), title: "initial".into(),
            body: String::new(), confirmed_deletions: Vec::new(), selected_files: vec!["one".into()],
        };
        let result = commit_changes(&payload).unwrap();
        assert!(result.committed && result.output.suggestion.is_none(), "{result:?}");
        assert_eq!(run_git(&payload.repo_path, &["ls-tree", "--name-only", "HEAD"]).unwrap(), "one");
        assert_eq!(run_git(&payload.repo_path, &["diff", "--cached", "--name-only"]).unwrap(), "other");
    }

    #[test]
    fn failed_selected_commit_restores_index() {
        let repo = temp_repo("restore-index");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("selected.txt"), "initial\n");
        write_file(&repo.join("staged.txt"), "initial\n");
        git(&repo, &["add", "--", "."]);
        git(&repo, &["commit", "-m", "initial"]);
        write_file(&repo.join("selected.txt"), "selected change\n");
        write_file(&repo.join("staged.txt"), "staged change\n");
        git(&repo, &["add", "--", "staged.txt"]);
        let hook = repo.join(".git").join("hooks").join("pre-commit");
        write_file(&hook, "#!/bin/sh\nexit 1\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("make hook executable");
        }

        let result = commit_changes(&GitCommitPayload {
            repo_path: repo.to_string_lossy().to_string(),
            title: "rejected commit".to_string(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: vec!["selected.txt".to_string()],
        });

        assert!(result.is_err());
        assert_eq!(run_git(&repo.to_string_lossy(), &["diff", "--cached", "--name-only"]).unwrap(), "staged.txt");
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn stages_and_unstages_selected_file() {
        let repo = temp_repo("stage-unstage");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("file.txt"), "initial\n");
        git(&repo, &["add", "--", "file.txt"]);
        git(&repo, &["commit", "-m", "initial"]);
        write_file(&repo.join("file.txt"), "changed\n");

        let payload = GitFilesActionPayload {
            repo_path: repo.to_string_lossy().to_string(),
            file_paths: vec!["file.txt".to_string()],
        };
        stage_files(&payload).expect("stage file");
        assert_eq!(run_git(&payload.repo_path, &["diff", "--cached", "--name-only"]).unwrap(), "file.txt");

        unstage_files(&payload).expect("unstage file");
        assert!(run_git(&payload.repo_path, &["diff", "--cached", "--name-only"]).unwrap().is_empty());
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn manages_branches_and_protects_current_branch() {
        let repo = temp_repo("branch-management");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("file.txt"), "initial\n");
        git(&repo, &["add", "--", "file.txt"]);
        git(&repo, &["commit", "-m", "initial"]);
        let repo_path = repo.to_string_lossy().to_string();

        create_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "feature/test".to_string() }, |_| {}).expect("create branch");
        assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "feature/test");
        assert!(load_git_snapshot(&repo_path, true).unwrap().branches.iter().any(|branch| branch.name == "feature/test"));
        assert!(delete_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "feature/test".to_string() }).is_err());

        let main_branch = run_git(&repo_path, &["branch", "--format=%(refname:short)"])
            .unwrap()
            .lines()
            .find(|branch| *branch != "feature/test")
            .expect("base branch")
            .to_string();
        switch_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: main_branch }, |_| {}).expect("switch branch");
        delete_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "feature/test".to_string() }).expect("delete branch");
        assert!(load_branches(&repo_path).unwrap().iter().all(|branch| branch.name != "feature/test"));
        assert!(switch_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "file.txt".to_string() }, |_| {}).is_err());
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn conflict_snapshot_defers_statistics_and_diff_never_runs_external_helpers() {
        let repo = temp_repo("conflict-status-only");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("translations.json"), "{\"value\":\"base\"}\n");
        write_file(&repo.join(".gitattributes"), "*.json diff=diagnostic\n");
        git(&repo, &["add", "--", "."]);
        git(&repo, &["commit", "-m", "base"]);
        let repo_path = repo.to_string_lossy().to_string();
        let base_branch = run_git(&repo_path, &["branch", "--show-current"]).unwrap();
        git(&repo, &["switch", "-c", "incoming"]);
        write_file(&repo.join("translations.json"), "{\"value\":\"incoming\"}\n");
        write_file(&repo.join("added.txt"), "non-conflicting change\n");
        git(&repo, &["add", "--", "."]);
        git(&repo, &["commit", "-m", "incoming"]);
        git(&repo, &["switch", &base_branch]);
        write_file(&repo.join("translations.json"), "{\"value\":\"local\"}\n");
        git(&repo, &["add", "--", "translations.json"]);
        git(&repo, &["commit", "-m", "local"]);
        write_file(&repo.join(".git/record-diff.sh"), "#!/bin/sh\necho invoked > .git/diff-helper-invoked\nexit 1\n");
        git(&repo, &["config", "diff.diagnostic.textconv", "sh .git/record-diff.sh"]);
        git(&repo, &["config", "diff.external", "sh .git/record-diff.sh"]);

        let result = merge_branch(&GitMergePayload {
            repo_path: repo_path.clone(), source_branch: "incoming".to_string(), no_fast_forward: false,
        }).expect("conflict is a recoverable merge result");
        assert!(result.stdout.contains("CONFLICT"));
        let snapshot = load_git_snapshot(&repo_path, true).expect("load conflicted repository");
        assert!(snapshot.repository_state.merge_in_progress);
        assert!(snapshot.status.iter().any(|file| file.path == "translations.json" && file.change_type == "updated-but-unmerged"));
        assert!(snapshot.staged_files.iter().any(|path| path == "added.txt"));
        assert!(snapshot.file_stats.is_empty(), "conflict refresh must not compute line statistics");
        let lightweight = load_git_snapshot_with_details(&repo_path, false, false)
            .expect("load working tree without branch and staged-file details");
        assert_eq!(lightweight.repo_root, snapshot.repo_root);
        assert_eq!(lightweight.branch, snapshot.branch);
        assert_eq!(lightweight.status, snapshot.status);
        assert!(lightweight.repository_state.merge_in_progress);
        assert!(lightweight.branches.is_empty());
        assert!(lightweight.staged_files.is_empty());
        let diff = load_file_diff(&repo_path, "translations.json", false, false).expect("built-in conflict diff");
        assert!(!diff.diff.is_empty());
        assert!(!repo.join(".git/diff-helper-invoked").exists());

        write_file(&repo.join("translations.json"), "{\"value\":\"resolved\"}\n");
        git(&repo, &["add", "--", "translations.json"]);
        continue_merge(&crate::git::models::GitRepoPayload { repo_path: repo_path.clone() }).expect("finish merge");
        write_file(&repo.join("translations.json"), "{\"value\":\"changed again\"}\n");
        let resolved = load_git_snapshot(&repo_path, true).expect("statistics resume after resolution");
        assert!(resolved.file_stats.iter().any(|stat| stat.path == "translations.json"));
        assert!(!repo.join(".git/diff-helper-invoked").exists());
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn merges_selected_branch_and_rejects_dirty_worktree() {
        let repo = temp_repo("merge-branch");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("file.txt"), "initial\n");
        git(&repo, &["add", "--", "file.txt"]);
        git(&repo, &["commit", "-m", "initial"]);
        let repo_path = repo.to_string_lossy().to_string();
        let base_branch = run_git(&repo_path, &["branch", "--show-current"]).expect("base branch");

        git(&repo, &["switch", "-c", "feature/merge"]);
        write_file(&repo.join("feature.txt"), "feature change\n");
        git(&repo, &["add", "--", "feature.txt"]);
        git(&repo, &["commit", "-m", "feature"]);
        git(&repo, &["switch", &base_branch]);

        merge_branch(&GitMergePayload {
            repo_path: repo_path.clone(),
            source_branch: "feature/merge".to_string(),
            no_fast_forward: false,
        })
        .expect("merge feature branch");
        assert!(run_git(&repo_path, &["merge-base", "--is-ancestor", "feature/merge", "HEAD"]).is_ok());

        git(&repo, &["switch", "-c", "feature/no-ff"]);
        write_file(&repo.join("no-ff.txt"), "no fast forward\n");
        git(&repo, &["add", "--", "no-ff.txt"]);
        git(&repo, &["commit", "-m", "no fast forward"]);
        git(&repo, &["switch", &base_branch]);
        merge_branch(&GitMergePayload {
            repo_path: repo_path.clone(),
            source_branch: "feature/no-ff".to_string(),
            no_fast_forward: true,
        })
        .expect("merge feature branch without fast-forward");
        assert_eq!(
            run_git(&repo_path, &["rev-list", "--parents", "-n", "1", "HEAD"])
                .expect("merge parents")
                .split_whitespace()
                .count(),
            3,
        );

        write_file(&repo.join("file.txt"), "uncommitted\n");
        let error = merge_branch(&GitMergePayload {
            repo_path,
            source_branch: "feature/merge".to_string(),
            no_fast_forward: true,
        })
        .expect_err("reject dirty worktree");
        assert!(error.contains("合并前请先提交"));
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn merge_waits_for_slow_worktree_write() {
        let repo = tempfile::tempdir().expect("create repository fixture");
        let root = repo.path();
        git(root, &["init", "-b", "main"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        write_file(&root.join(".gitattributes"), "slow.ts text eol=lf filter=slow\n");
        git(root, &["add", ".gitattributes"]);
        git(root, &["commit", "-m", "base"]);
        git(root, &["switch", "-c", "target"]);
        let target_content = "export const branch = 'target'\n";
        write_file(&root.join("slow.ts"), target_content);
        git(root, &["add", "slow.ts"]);
        git(root, &["commit", "-m", "target"]);
        git(root, &["switch", "main"]);
        git(root, &["config", "filter.slow.clean", "cat"]);
        git(root, &["config", "filter.slow.smudge", "sleep 61 && cat"]);
        git(root, &["config", "filter.slow.required", "true"]);

        let repo_path = root.to_string_lossy().into_owned();
        let start = std::time::Instant::now();
        merge_branch(&GitMergePayload {
            repo_path: repo_path.clone(),
            source_branch: "target".to_string(),
            no_fast_forward: false,
        })
        .expect("let Git finish writing even after the old merge deadline");

        assert!(start.elapsed() > std::time::Duration::from_secs(60));
        assert_eq!(run_git(&repo_path, &["rev-parse", "HEAD"]).unwrap(), run_git(&repo_path, &["rev-parse", "target"]).unwrap());
        assert_eq!(fs::read_to_string(root.join("slow.ts")).unwrap(), target_content);
        assert!(run_git(&repo_path, &["status", "--porcelain"]).unwrap().is_empty());
        assert!(!root.join(".git/index.lock").exists());
    }

    #[test]
    fn lists_remote_branches_and_checks_them_out_with_tracking() {
        let repo = temp_repo("remote-branch-checkout");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "lumina@example.test"]);
        write_file(&repo.join("file.txt"), "initial\n");
        git(&repo, &["add", "--", "file.txt"]);
        git(&repo, &["commit", "-m", "initial"]);
        let repo_path = repo.to_string_lossy().to_string();
        git(&repo, &["remote", "add", "origin", "https://example.test/repo.git"]);
        git(&repo, &["update-ref", "refs/remotes/origin/release", "HEAD"]);

        let branches = load_branches(&repo_path).expect("load branches");
        assert!(branches.iter().any(|branch| branch.name == "origin/release" && matches!(branch.kind, GitBranchKind::Remote)));

        let payload = GitRemoteBranchCheckoutPayload {
            repo_path: repo_path.clone(),
            remote_branch: "origin/release".to_string(),
            local_branch: "release".to_string(),
        };
        checkout_remote_branch(&payload, |_| {}).expect("checkout tracked remote branch");

        assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "release");
        assert_eq!(run_git(&repo_path, &["config", "branch.release.remote"]).unwrap(), "origin");
        assert_eq!(run_git(&repo_path, &["config", "branch.release.merge"]).unwrap(), "refs/heads/release");
        let branches = load_branches(&repo_path).unwrap();
        assert!(branches.iter().any(|branch| branch.name == "release" && branch.current && branch.upstream.as_deref() == Some("origin/release")));

        git(&repo, &["switch", "-"]);
        checkout_remote_branch(&payload, |_| {}).expect("switch to existing branch with matching upstream");
        assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "release");
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn remote_checkout_refuses_same_name_with_different_upstream() {
        let repo = tempfile::tempdir().expect("create repository fixture");
        let root = repo.path();
        git(root, &["init", "-b", "main"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        git(root, &["commit", "--allow-empty", "-m", "base"]);
        git(root, &["remote", "add", "origin", "https://example.test/repo.git"]);
        git(root, &["remote", "add", "backup", "https://example.test/backup.git"]);
        git(root, &["update-ref", "refs/remotes/origin/release", "HEAD"]);
        git(root, &["update-ref", "refs/remotes/backup/release", "HEAD"]);
        git(root, &["branch", "--track", "release", "refs/remotes/backup/release"]);

        let repo_path = root.to_string_lossy().into_owned();
        let mut payload = GitRemoteBranchCheckoutPayload {
            repo_path: repo_path.clone(),
            remote_branch: "origin/release".to_string(),
            local_branch: "release".to_string(),
        };
        let error = checkout_remote_branch(&payload, |_| {}).expect_err("refuse mismatched upstream");
        assert!(error.contains("backup/release"));
        assert!(error.contains("其他本地分支名"));
        assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "main");
        assert_eq!(run_git(&repo_path, &["config", "branch.release.remote"]).unwrap(), "backup");

        git(root, &["branch", "--unset-upstream", "release"]);
        assert!(checkout_remote_branch(&payload, |_| {}).unwrap_err().contains("未设置"));
        assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "main");

        payload.local_branch = "release-origin".to_string();
        checkout_remote_branch(&payload, |_| {}).expect("check out with an alternate local name");
        assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "release-origin");
        assert_eq!(run_git(&repo_path, &["rev-parse", "--symbolic-full-name", "@{u}"]).unwrap(), "refs/remotes/origin/release");
    }

    #[test]
    fn checkout_and_commit_handle_path_lists_larger_than_windows_argv() {
        let repo = tempfile::tempdir().expect("create repository fixture");
        let root = repo.path();
        let repo_path = root.to_string_lossy().into_owned();
        git(root, &["init", "-b", "main"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        git(root, &["config", "core.autocrlf", "false"]);
        write_file(&root.join(".gitattributes"), "*.ts text eol=crlf\n");
        write_file(&root.join("other.txt"), "original\n");
        let paths: Vec<_> = (0..410).map(|i| {
            format!("fixtures/long-nested-directory-for-windows-command-line/long-source-name-for-pathspec-{i:04}.ts")
        }).collect();
        assert!(paths.iter().map(|path| path.len() + 1).sum::<usize>() > 32_767);
        for path in &paths {
            write_file(&root.join(path), "main\r\n");
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "base"]);
        git(root, &["switch", "-c", "target"]);
        for path in &paths {
            write_file(&root.join(path), "target content\r\n");
        }
        git(root, &["commit", "-am", "target"]);
        git(root, &["switch", "main"]);
        for path in &paths {
            write_file(&root.join(path), "main\n");
        }
        assert_eq!(run_git_raw(&repo_path, &["status", "--porcelain"]).unwrap().lines().count(), paths.len());
        switch_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "target".to_string() }, |_| {}).unwrap();
        assert_eq!(fs::read(root.join(&paths[0])).unwrap(), b"target content\r\n");

        for path in &paths {
            write_file(&root.join(path), "new content\r\n");
        }
        write_file(&root.join("other.txt"), "staged separately\n");
        git(root, &["add", "other.txt"]);
        let mut phases = Vec::new();
        commit_changes_with_progress(&GitCommitPayload {
            repo_path: repo_path.clone(),
            title: "bulk selected changes".to_string(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: paths.clone(),
        }, |event| {
            if let Some(phase) = event.phase { phases.push(phase); }
        }).unwrap();
        assert_eq!(phases.first().map(String::as_str), Some("Validating files"));
        assert!(phases.iter().any(|phase| phase == "Restoring index"));
        assert_eq!(run_git(&repo_path, &["show", "--format=", "--name-only", "HEAD"]).unwrap().lines().count(), paths.len());
        assert_eq!(run_git(&repo_path, &["diff", "--cached", "--name-only"]).unwrap(), "other.txt");
        assert!(!root.join(".git/index.lock").exists());
    }

    #[test]
    fn selected_patch_batch_keeps_staged_and_unstaged_patches_with_their_paths() {
        let repo = tempfile::tempdir().expect("create repository fixture");
        let root = repo.path();
        let repo_path = root.to_string_lossy();
        git(root, &["init", "-b", "main"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        for path in ["folder space/a b.txt", "中文[1].txt", "unselected.txt"] {
            write_file(&root.join(path), "initial\n");
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "base"]);
        write_file(&root.join("folder space/a b.txt"), "staged evidence\n");
        git(root, &["add", "--", "folder space/a b.txt"]);
        write_file(&root.join("folder space/a b.txt"), "worktree evidence\n");
        write_file(&root.join("中文[1].txt"), "second file evidence\n");
        write_file(&root.join("unselected.txt"), "unselected evidence\n");

        let paths = ["中文[1].txt", "folder space/a b.txt"];
        let batched = load_selected_file_diffs(&repo_path, &paths).unwrap();
        for path in paths {
            assert_eq!(batched[path], load_selected_file_diff(&repo_path, path).unwrap());
        }
        assert!(!batched.values().any(|diff| diff.contains("unselected evidence")));
    }

    #[test]
    fn branch_actions_refresh_eol_phantoms_without_staging_real_edits() {
        for action in ["local", "remote", "create"] {
            let repo = temp_repo(&format!("branch-eol-{}", action));
            git(&repo, &["init", "-b", "main"]);
            git(&repo, &["config", "user.name", "Halowake Test"]);
            git(&repo, &["config", "user.email", "halowake@example.test"]);
            git(&repo, &["config", "core.autocrlf", "false"]);
            write_file(&repo.join(".gitattributes"), "*.ts text eol=crlf\n");
            let phantom_names = ["file.ts", "space name.ts", "中文.ts", "literal[1].ts"];
            for name in phantom_names {
                write_file(&repo.join(name), "base\r\n");
            }
            write_file(&repo.join("staged.txt"), "base\n");
            write_file(&repo.join("unstaged.txt"), "base\n");
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-m", "base"]);
            git(&repo, &["switch", "-c", "target"]);
            for name in phantom_names {
                write_file(&repo.join(name), "target\r\n");
            }
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-m", "target"]);
            git(&repo, &["remote", "add", "origin", "https://example.test/repo.git"]);
            git(&repo, &["update-ref", "refs/remotes/origin/release", "HEAD"]);
            git(&repo, &["switch", "main"]);
            for name in phantom_names {
                write_file(&repo.join(name), "base\n");
            }
            write_file(&repo.join("staged.txt"), "staged edit\n");
            git(&repo, &["add", "staged.txt"]);
            write_file(&repo.join("unstaged.txt"), "unstaged edit\n");
            write_file(&repo.join("untracked.txt"), "untracked edit\n");
            let repo_path = repo.to_string_lossy().to_string();
            let staged_before = run_git_raw(&repo_path, &["diff", "--cached", "--binary"]).unwrap();
            let index_before = fs::read(repo.join(".git/index")).unwrap();
            assert!(load_git_status(&repo_path).unwrap().iter().all(|file| !file.path.ends_with(".ts")));
            assert_eq!(fs::read(repo.join(".git/index")).unwrap(), index_before, "status must stay read-only");

            let expected_branch = match action {
                "local" => {
                    switch_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "target".to_string() }, |_| {}).unwrap();
                    "target"
                }
                "remote" => {
                    checkout_remote_branch(&GitRemoteBranchCheckoutPayload {
                        repo_path: repo_path.clone(), remote_branch: "origin/release".to_string(), local_branch: "release".to_string(),
                    }, |_| {}).unwrap();
                    assert_eq!(run_git(&repo_path, &["rev-parse", "--abbrev-ref", "@{u}"]).unwrap(), "origin/release");
                    "release"
                }
                _ => {
                    create_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "new".to_string() }, |_| {}).unwrap();
                    "new"
                }
            };
            assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), expected_branch);
            assert_eq!(run_git_raw(&repo_path, &["diff", "--cached", "--binary"]).unwrap(), staged_before);
            assert_eq!(fs::read(repo.join("unstaged.txt")).unwrap(), b"unstaged edit\n");
            assert_eq!(fs::read(repo.join("untracked.txt")).unwrap(), b"untracked edit\n");
            let raw_status = run_git_raw(&repo_path, &["status", "--porcelain"]).unwrap();
            assert!(raw_status.lines().all(|line| !line.ends_with(".ts")));
            for name in phantom_names {
                let expected: &[u8] = if action == "create" { b"base\n" } else { b"target\r\n" };
                assert_eq!(fs::read(repo.join(name)).unwrap(), expected);
            }
            assert!(!repo.join(".git/index.lock").exists());
            fs::remove_dir_all(&repo).expect("remove temp repo");
        }
    }

    #[test]
    fn branch_checkout_waits_for_slow_worktree_write() {
        let repo = tempfile::tempdir().expect("create checkout repository");
        let root = repo.path();
        git(root, &["init", "-b", "main"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        git(root, &["config", "checkout.workers", "1"]);
        write_file(&root.join(".gitattributes"), "*.ts text eol=lf\nslow.ts filter=slow\n");
        write_file(&root.join("first.ts"), "export const branch = 'main'\n");
        write_file(&root.join("slow.ts"), "export const branch = 'main'\n");
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "base"]);
        git(root, &["switch", "-c", "target"]);
        write_file(&root.join("first.ts"), "export const branch = 'target'\n");
        write_file(&root.join("slow.ts"), "export const branch = 'target'\n");
        git(root, &["commit", "-am", "target"]);
        git(root, &["switch", "main"]);

        // The smudge filter runs inside checkout before Git writes the file
        // or commits its index. It takes longer than the old 30-second limit.
        git(root, &["config", "filter.slow.clean", "cat"]);
        git(root, &["config", "filter.slow.smudge", "printf 'filter started\\n' >&2; sleep 31 && cat"]);
        git(root, &["config", "filter.slow.required", "true"]);
        let repo_path = root.to_string_lossy().into_owned();
        let start = std::time::Instant::now();

        let mut progress = Vec::new();
        switch_branch(&GitBranchPayload {
            repo_path: repo_path.clone(),
            branch: "target".to_string(),
        }, |event| progress.push(event))
        .expect("finish the checkout even when the file filter is slow");

        assert!(start.elapsed() > std::time::Duration::from_secs(30));
        assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "target");
        let target_content = b"export const branch = 'target'\n";
        assert_eq!(fs::read(root.join("first.ts")).unwrap(), target_content);
        assert_eq!(fs::read(root.join("slow.ts")).unwrap(), target_content);
        assert!(run_git(&repo_path, &["status", "--porcelain"]).unwrap().is_empty());
        assert!(!root.join(".git/index.lock").exists());
        assert_eq!(progress[0].phase.as_deref(), Some("Preparing index"));
        assert_eq!(progress[1].phase.as_deref(), Some("Updating worktree"));
        assert!(progress.iter().any(|event| event.stream == "stderr" && event.text.contains("filter started")));
    }

    #[test]
    fn branch_checkout_preserves_real_conflicting_edits() {
        for staged in [false, true] {
            let repo = temp_repo("branch-real-edit");
            git(&repo, &["init", "-b", "main"]);
            git(&repo, &["config", "user.name", "Halowake Test"]);
            git(&repo, &["config", "user.email", "halowake@example.test"]);
            git(&repo, &["config", "core.autocrlf", "false"]);
            write_file(&repo.join(".gitattributes"), "*.ts text eol=crlf\n");
            write_file(&repo.join("phantom.ts"), "base\r\n");
            write_file(&repo.join("real.txt"), "base\n");
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-m", "base"]);
            git(&repo, &["switch", "-c", "target"]);
            write_file(&repo.join("real.txt"), "target\n");
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-m", "target"]);
            git(&repo, &["switch", "main"]);
            write_file(&repo.join("phantom.ts"), "base\n");
            write_file(&repo.join("real.txt"), "local edit\n");
            if staged { git(&repo, &["add", "real.txt"]); }
            let repo_path = repo.to_string_lossy().to_string();
            let staged_before = run_git_raw(&repo_path, &["diff", "--cached", "--binary"]).unwrap();
            let error = switch_branch(&GitBranchPayload { repo_path: repo_path.clone(), branch: "target".to_string() }, |_| {}).unwrap_err();
            assert!(error.contains("would be overwritten"));
            assert!(error.contains("git stash"));
            assert!(!error.contains("再拉取"));
            assert_eq!(run_git(&repo_path, &["branch", "--show-current"]).unwrap(), "main");
            assert_eq!(run_git_raw(&repo_path, &["diff", "--cached", "--binary"]).unwrap(), staged_before);
            assert_eq!(fs::read(repo.join("real.txt")).unwrap(), b"local edit\n");
            assert_eq!(fs::read(repo.join("phantom.ts")).unwrap(), b"base\n");
            assert!(!repo.join(".git/index.lock").exists());
            fs::remove_dir_all(&repo).expect("remove temp repo");
        }
    }

    #[test]
    fn snapshot_omits_eol_phantoms_and_tracked_empty_diff_stays_empty() {
        let repo = temp_repo("phantom-status");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "halowake@example.test"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        write_file(&repo.join(".gitattributes"), "*.ts text eol=crlf\n");
        write_file(&repo.join("file.ts"), "export const a = 1;\r\n");
        write_file(&repo.join("space name.ts"), "export const b = 1;\r\n");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "initial"]);
        let repo_path = repo.to_string_lossy();
        let index_path = repo.join(".git/index");
        write_file(&repo.join("file.ts"), "export const a = 1;\n");
        write_file(&repo.join("space name.ts"), "export const b = 1;\n");
        assert!(run_git_raw(&repo_path, &["status", "--porcelain"]).unwrap().contains("file.ts"));
        let index_before = fs::read(&index_path).unwrap();

        assert!(load_git_snapshot(&repo_path, true).unwrap().status.is_empty());
        assert!(load_selected_file_diff(&repo_path, "file.ts").unwrap().is_empty());
        assert_eq!(fs::read(&index_path).unwrap(), index_before);
        assert_eq!(fs::read(repo.join("file.ts")).unwrap(), b"export const a = 1;\n");

        write_file(&repo.join("new.ts"), "export const added = 1;\n");
        let untracked_diff = load_selected_file_diff(&repo_path, "new.ts").unwrap();
        assert!(untracked_diff.contains("new file mode"));
        assert!(untracked_diff.contains("+export const added = 1;"));
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn snapshot_candidates_from_subdirectory_use_literal_repository_paths() {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        git(root, &["init"]);
        git(root, &["config", "user.name", "Halowake Test"]);
        git(root, &["config", "user.email", "halowake@example.test"]);
        git(root, &["config", "core.autocrlf", "false"]);
        git(root, &["config", "diff.relative", "true"]);
        write_file(&root.join(".gitattributes"), "*.ts text eol=crlf\n");
        for name in ["nested/space [1].ts", "nested/space 1.ts", "外部.ts", "--name-only.ts"] {
            write_file(&root.join(name), "before\r\n");
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "initial"]);
        write_file(&root.join("nested/space 1.ts"), "before\n");
        for name in ["nested/space [1].ts", "外部.ts", "--name-only.ts"] {
            write_file(&root.join(name), "after change\n");
        }
        let index = fs::read(root.join(".git/index")).unwrap();
        let snapshot = load_git_snapshot_with_details(root.join("nested").to_str().unwrap(), true, false).unwrap();
        let mut paths = snapshot.status.iter().map(|f| f.path.as_str()).collect::<Vec<_>>();
        paths.sort();
        assert_eq!(paths, ["--name-only.ts", "nested/space [1].ts", "外部.ts"]);
        assert_eq!(snapshot.file_stats.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(), paths);
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    }

    #[test]
    fn snapshot_stats_bound_worktree_paths_without_truncating_or_hiding_staged_edits() {
        let (repo, payload) = selected_repo();
        let root = repo.path();
        for path in ["space [1].ts", "space 1.ts"] {
            write_file(&root.join(path), "initial\n");
        }
        git(root, &["add", "."]);
        git(root, &["commit", "-m", "stats fixture"]);
        write_file(&root.join("other.txt"), "index only\n");
        git(root, &["add", "other.txt"]);
        for path in ["space [1].ts", "space 1.ts"] {
            write_file(&root.join(path), "real worktree edit\n");
        }
        let paths = |filter: Option<&[&str]>| {
            load_file_stats_for_paths(&payload.repo_path, filter).unwrap().into_iter()
                .map(|entry| entry.path).collect::<Vec<_>>()
        };
        assert_eq!(paths(Some(&[])), ["other.txt"]);
        assert_eq!(paths(Some(&["space [1].ts"])), ["other.txt", "space [1].ts"]);
        let all = paths(None);
        assert_eq!(all, ["other.txt", "space 1.ts", "space [1].ts"]);
        let mut many = vec!["unchanged"; 256];
        many.extend(["space 1.ts", "space [1].ts"]);
        assert_eq!(paths(Some(&many)), all);
        let long = "长".repeat(12_100);
        assert_eq!(paths(Some(&[&long, "space 1.ts", "space [1].ts"])), all);
    }

    #[test]
    fn status_preserves_real_binary_staged_deleted_and_untracked_changes() {
        let repo = temp_repo("real-status");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "halowake@example.test"]);
        git(&repo, &["config", "status.renames", "true"]);
        git(&repo, &["config", "diff.renames", "true"]);
        let staged_name = "staged 中文.ts";
        for name in ["file.ts", "space name.ts", "中文.ts", staged_name, "deleted.ts", "mode.ts"] {
            write_file(&repo.join(name), "initial\n");
        }
        fs::write(repo.join("binary.dat"), b"\0initial").unwrap();
        write_file(&repo.join("old name.ts"), "renamed content\n");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-m", "initial"]);
        for name in ["file.ts", "space name.ts", "中文.ts", staged_name] {
            write_file(&repo.join(name), "changed\n");
        }
        fs::remove_file(repo.join("deleted.ts")).unwrap();
        fs::write(repo.join("binary.dat"), b"\0changed").unwrap();
        write_file(&repo.join("new.ts"), "new\n");
        // Simulate a worktree executable-bit difference, including on Windows.
        git(&repo, &["update-index", "--chmod=+x", "mode.ts"]);
        git(&repo, &["commit", "-m", "executable"]);
        git(&repo, &["config", "core.filemode", "true"]);
        git(&repo, &["add", staged_name]);
        git(&repo, &["mv", "old name.ts", "new name.ts"]);
        let repo_path = repo.to_string_lossy();
        let snapshot = load_git_snapshot(&repo_path, true).unwrap();
        assert_eq!(snapshot.status.len(), 9);
        for (path, x, y) in [
            ("binary.dat", " ", "M"),
            ("space name.ts", " ", "M"),
            ("new.ts", "?", "?"),
            (staged_name, "M", " "),
            ("deleted.ts", " ", "D"),
            ("mode.ts", " ", "M"),
        ] {
            assert!(snapshot.status.iter().any(|file| file.path == path && file.x == x && file.y == y), "{path}");
        }
        let renamed = snapshot.status.iter().find(|file| file.path == "new name.ts").unwrap();
        assert_eq!(renamed.original_path.as_deref(), Some("old name.ts"));
        assert_eq!(renamed.change_type, "renamed");
        assert!(snapshot.staged_files.iter().any(|path| path == staged_name));
        for (path, added, removed) in [
            ("space name.ts", Some(1), Some(1)),
            (staged_name, Some(1), Some(1)),
            ("new name.ts", Some(0), Some(0)),
            ("binary.dat", None, None),
        ] {
            assert!(snapshot.file_stats.iter().any(|stat| stat.path == path && stat.added == added && stat.removed == removed), "{path}");
        }
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }

    #[test]
    fn commit_phantom_diff_calibrates_index_and_succeeds() {
        let repo = temp_repo("phantom-diff-commit");
        git(&repo, &["init"]);
        git(&repo, &["config", "user.name", "Halowake Test"]);
        git(&repo, &["config", "user.email", "halowake@example.test"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        write_file(&repo.join(".gitattributes"), "*.ts text eol=crlf\n");
        let ts_file = repo.join("file.ts");
        write_file(&ts_file, "export const a = 1;\r\n");
        git(&repo, &["add", "--", "."]);
        git(&repo, &["commit", "-m", "initial"]);

        // Simulate editor saving with LF line endings
        fs::write(&ts_file, b"export const a = 1;\n").unwrap();
        assert!(run_git(&repo.to_string_lossy(), &["status", "--porcelain"]).unwrap().contains("file.ts"));

        let original_head = run_git(&repo.to_string_lossy(), &["rev-parse", "HEAD"]).unwrap();
        let original_index = run_git_raw(&repo.to_string_lossy(), &["ls-files", "--stage", "-z"]).unwrap();
        let result = commit_changes(&GitCommitPayload {
            repo_path: repo.to_string_lossy().to_string(),
            title: "try phantom commit".to_string(),
            body: String::new(),
            confirmed_deletions: Vec::new(),
            selected_files: vec!["file.ts".to_string()],
        });

        assert!(result.is_ok());
        let command_result = result.unwrap();
        assert!(command_result.output.message.contains("无代码差异"));
        assert!(run_git(&repo.to_string_lossy(), &["status", "--porcelain"]).unwrap().trim().is_empty());
        assert_eq!(run_git(&repo.to_string_lossy(), &["rev-parse", "HEAD"]).unwrap(), original_head);
        assert_eq!(run_git_raw(&repo.to_string_lossy(), &["ls-files", "--stage", "-z"]).unwrap(), original_index);
        assert_eq!(serde_json::to_value(command_result).unwrap()["committed"], false);
        fs::remove_dir_all(&repo).expect("remove temp repo");
    }
}
