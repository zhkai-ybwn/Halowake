use std::{collections::{HashMap, HashSet}, fs, io::Write, path::PathBuf, thread};

use crate::git::models::{
    GitFileActionPayload, GitFileDiffResponse, GitFileStat, GitSnapshot, ParsedGitFile,
};
use crate::git::parser::parse_git_status_z;

use super::branches::load_branches;
use super::process::{
    git_command, run_command_with_timeout, run_git, run_git_raw, run_git_with_paths,
    DEFAULT_GIT_COMMAND_TIMEOUT,
};
use super::sync::load_repository_state;

pub(super) fn tracked_status(repo_path: &str) -> Result<Vec<ParsedGitFile>, String> {
    let raw = run_git_raw(repo_path, &["--no-optional-locks", "status", "--porcelain=v1", "-z", "--untracked-files=no"])?;
    Ok(parse_git_status_z(&raw))
}

fn staged_file_diff(repo_path: &str, file_path: &str, unified: &str) -> Result<String, String> {
    let args = ["--literal-pathspecs", "diff", "--cached", unified, "--no-color", "--no-ext-diff", "--no-textconv", "--", file_path];
    let patch = run_git_raw(repo_path, &args)?;
    // A path-limited rename looks like an addition until Git sees both paths.
    if patch.lines().take(3).any(|line| line.starts_with("new file mode")) {
        if let Some(source) = tracked_status(repo_path)?.into_iter()
            .find(|file| file.path == file_path && file.change_type == "renamed")
            .and_then(|file| file.original_path)
        {
            let mut both = args.to_vec();
            both.push(&source);
            return run_git_raw(repo_path, &both);
        }
    }
    Ok(patch)
}

pub fn load_git_status(repo_path: &str) -> Result<Vec<ParsedGitFile>, String> {
    load_status_with_unchanged_paths(repo_path, "--untracked-files=all").map(|(status, _)| status)
}

// Porcelain -z paths are literal and relative to the repository root, even when
// the user opened a subdirectory. Never pass a truncated or lossy selection.
// For a broad change set, one unrestricted diff is cheaper than argv batches.
fn worktree_diff(repo_path: &str, flags: &[&str], paths: Option<&[&str]>) -> Result<String, String> {
    // An inherited GIT_LITERAL_PATHSPECS would make Git treat the :(top,literal)
    // prefix as part of the filename. Enable pathspec syntax only for this command.
    let mut args = vec![
        "--no-optional-locks", "--no-literal-pathspecs", "diff", "--no-relative",
        "-z", "--no-ext-diff", "--no-textconv",
    ];
    args.extend_from_slice(flags);
    args.push("--");
    let mut specs = Vec::new();
    if let Some(paths) = paths {
        if paths.is_empty() {
            return Ok(String::new());
        }
        let mut units = 0;
        for path in paths {
            units += 2 * path.encode_utf16().count() + 20;
            if paths.len() > 256 || units > 24_000 || path.is_empty() || path.contains('\u{fffd}') {
                return run_git_raw(repo_path, &args);
            }
            specs.push(format!(":(top,literal){path}"));
        }
        args.extend(specs.iter().map(String::as_str));
    }
    run_git_raw(repo_path, &args)
}

fn load_status_with_unchanged_paths(repo_path: &str, untracked: &str) -> Result<(Vec<ParsedGitFile>, Vec<String>), String> {
    let output = run_git_raw(
        repo_path,
        &["--no-optional-locks", "status", "--porcelain=v1", "-z", untracked],
    )?;
    let mut status = parse_git_status_z(&output);
    // A staged deletion plus an untracked replacement produces two entries
    // for one path. Until deletion is committed or unstaged, preview only the
    // staged operation, never the local replacement's content.
    let removals: HashSet<_> = status.iter().filter(|file| file.x == "D")
        .map(|file| file.path.clone()).collect();
    if !removals.is_empty() {
        status.retain(|file| file.change_type != "untracked" || !removals.contains(&file.path));
    }
    let unstaged_only_modified = |file: &ParsedGitFile| file.x == " " && file.y == "M";
    let candidates: Vec<_> = status.iter().filter(|file| unstaged_only_modified(file))
        .map(|file| file.path.as_str()).collect();

    // Git's clean conversion can eliminate an EOL-only change. Name-only also
    // keeps binary and executable-bit changes that have no line counts.
    let changed = worktree_diff(repo_path,
        &["--name-only", "--no-renames", "--ignore-submodules=none"], Some(&candidates))?;
    let changed: HashSet<&str> = changed.split_terminator('\0').collect();
    let mut unchanged_paths = Vec::new();
    status.retain(|file| {
        if !unstaged_only_modified(file) || changed.contains(file.path.as_str()) {
            return true;
        }
        unchanged_paths.push(file.path.clone());
        false
    });
    Ok((status, unchanged_paths))
}

pub(super) struct IndexRefreshLock(pub(super) PathBuf);

impl IndexRefreshLock {
    fn path_for(index: &std::path::Path) -> PathBuf {
        let mut path = index.as_os_str().to_os_string();
        path.push(".lock");
        PathBuf::from(path)
    }
}

impl Drop for IndexRefreshLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub(super) fn refresh_unchanged_index_entries(repo_path: &str) -> Result<(), String> {
    let (_, unchanged_paths) = load_status_with_unchanged_paths(repo_path, "--untracked-files=no")?;
    if unchanged_paths.is_empty() {
        return Ok(());
    }

    let index_path = PathBuf::from(run_git(repo_path, &["rev-parse", "--git-path", "index"])?);
    let index_path = if index_path.is_absolute() {
        index_path
    } else {
        std::env::current_dir().map_err(|error| format!("读取当前目录失败: {}", error))?
            .join(repo_path).join(index_path)
    };
    let original_index = fs::read(&index_path).map_err(|error| format!("读取 Git 索引失败: {}", error))?;
    let index_dir = index_path.parent().ok_or("无法确定 Git 索引目录。")?;
    let mut candidate = tempfile::Builder::new().prefix("halowake-index-").tempfile_in(index_dir)
        .map_err(|error| format!("创建临时 Git 索引失败: {error}"))?;
    candidate.write_all(&original_index).map_err(|error| format!("复制 Git 索引失败: {error}"))?;
    let candidate = candidate.into_temp_path();
    let _candidate_lock = IndexRefreshLock(IndexRefreshLock::path_for(&candidate));

    // Validate in a private index. Lock the real index only when publishing
    // and only if it is still the one we copied.
    let run_in_index = |args: &[&str]| -> Result<Vec<u8>, String> {
        let mut command = git_command(repo_path);
        command.env("GIT_INDEX_FILE", candidate.as_os_str()).args(args);
        let output = run_command_with_timeout(command, DEFAULT_GIT_COMMAND_TIMEOUT, "git index refresh")?;
        if !output.status.success() {
            return Err(format!("校准 Git 索引失败: {}", String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(output.stdout)
    };
    let entries_before = run_in_index(&["ls-files", "--stage", "-z"])?;
    let mut command = git_command(repo_path);
    command.env("GIT_INDEX_FILE", candidate.as_os_str());
    let added = run_git_with_paths(
        command,
        &["--literal-pathspecs", "add", "--pathspec-from-file=-", "--pathspec-file-nul"],
        unchanged_paths.iter().map(String::as_str),
        DEFAULT_GIT_COMMAND_TIMEOUT,
    )?;
    if !added.status.success() {
        return Err(format!("校准 Git 索引失败: {}", String::from_utf8_lossy(&added.stderr).trim()));
    }
    let entries_after = run_in_index(&["ls-files", "--stage", "-z"])?;
    if entries_before != entries_after {
        // The candidate now has an actual content/mode change. Discard the
        // temporary index and let checkout apply Git's normal protections.
        return Ok(());
    }
    let lock_path = IndexRefreshLock::path_for(&index_path);
    let lock_file = fs::OpenOptions::new().write(true).create_new(true).open(&lock_path)
        .map_err(|error| format!("校准 Git 索引失败，无法锁定索引: {error}"))?;
    let _index_lock = IndexRefreshLock(lock_path);
    drop(lock_file);
    if fs::read(&index_path).map_err(|error| format!("读取 Git 索引失败: {}", error))? != original_index {
        return Err("Git 索引已被其他程序修改，请刷新后重试。".to_string());
    }
    fs::rename(candidate.as_os_str(), &index_path).map_err(|error| format!("更新 Git 索引失败: {}", error))?;
    Ok(())
}

pub fn load_git_snapshot(repo_path: &str, include_stats: bool) -> Result<GitSnapshot, String> {
    load_git_snapshot_with_details(repo_path, include_stats, true)
}

pub fn load_git_snapshot_with_details(
    repo_path: &str,
    include_stats: bool,
    include_details: bool,
) -> Result<GitSnapshot, String> {
    super::selection::recover_if_needed(repo_path)?;
    let (repo_root, branch, repository_state, status, staged_files, file_stats, branches) =
        thread::scope(|scope| {
            let repo_root =
                scope.spawn(|| run_git(repo_path, &["rev-parse", "--show-toplevel"]));
            let branch = scope.spawn(|| run_git(repo_path, &["branch", "--show-current"]));
            let repository_state = scope.spawn(|| load_repository_state(repo_path));
            let status = scope.spawn(|| load_git_status(repo_path));
            let details = include_details.then(|| {
                let staged_files = scope.spawn(|| {
                    run_git_raw(repo_path, &[
                        "diff", "--cached", "--name-only", "-z", "--no-ext-diff", "--no-textconv",
                    ]).map(|output| output.split_terminator('\0').map(str::to_string).collect())
                });
                (staged_files, scope.spawn(|| load_branches(repo_path)))
            });
            let status = status
                .join()
                .map_err(|_| "读取文件状态任务异常".to_string())??;
            let file_stats = if include_stats && !status.iter().any(|file| file.change_type == "updated-but-unmerged") {
                let paths = status.iter().filter(|file| file.unstaged && file.change_type != "untracked")
                    .flat_map(|file| std::iter::once(file.path.as_str()).chain(file.original_path.as_deref()))
                    .collect::<Vec<_>>();
                load_file_stats_for_paths(repo_path, Some(&paths))?
            } else {
                vec![]
            };
            let (staged_files, branches) = match details {
                Some((staged_files, branches)) => (
                    staged_files.join().map_err(|_| "读取暂存文件任务异常".to_string())??,
                    branches.join().map_err(|_| "读取分支任务异常".to_string())??,
                ),
                None => (vec![], vec![]),
            };

            Ok::<_, String>((
                repo_root
                    .join()
                    .map_err(|_| "读取仓库根目录任务异常".to_string())??,
                branch
                    .join()
                    .map_err(|_| "读取当前分支任务异常".to_string())??,
                repository_state
                    .join()
                    .map_err(|_| "读取仓库状态任务异常".to_string())?,
                status,
                staged_files,
                file_stats,
                branches,
            ))
        })?;

    Ok(GitSnapshot {
        repo_path: repo_path.to_string(),
        repo_root: crate::project_path::identity(&repo_root),
        branch,
        repository_state,
        status,
        staged_files,
        // Selected-file prompts load only the necessary diffs on demand.
        staged_diff: String::new(),
        file_stats,
        branches,
    })
}

pub fn load_file_diff(
    repo_path: &str,
    file_path: &str,
    staged: bool,
    full_context: bool,
) -> Result<GitFileDiffResponse, String> {
    let unified = if full_context {
        "--unified=2147483647"
    } else {
        "--unified=3"
    };
    let diff = if staged {
        staged_file_diff(repo_path, file_path, unified)?
    } else {
        run_git_raw(repo_path, &["--literal-pathspecs", "diff", unified, "--no-color", "--no-ext-diff", "--no-textconv", "--", file_path])?
    };

    Ok(GitFileDiffResponse {
        file_path: file_path.to_string(),
        staged,
        diff,
    })
}

pub fn load_file_head_diff(
    payload: &GitFileActionPayload,
) -> Result<GitFileDiffResponse, String> {
    let diff = load_selected_file_diff_with_context(
        &payload.repo_path,
        &payload.file_path,
        payload.full_context.unwrap_or(false),
    )?;

    Ok(GitFileDiffResponse {
        file_path: payload.file_path.clone(),
        staged: false,
        diff,
    })
}

pub fn load_selected_file_diff(repo_path: &str, file_path: &str) -> Result<String, String> {
    load_selected_file_diff_with_context(repo_path, file_path, false)
}

// Keep Windows argv bounded for commands that do not support --pathspec-from-file.
pub(crate) fn load_selected_file_diffs<'a>(
    repo_path: &str,
    paths: &[&'a str],
) -> Result<HashMap<&'a str, String>, String> {
    let mut diffs = HashMap::new();
    let mut start = 0;
    while start < paths.len() {
        let mut end = start;
        let mut command_units = 0;
        for path in &paths[start..] {
            command_units += 2 * path.encode_utf16().count() + 3;
            if command_units > 24_000 && end > start {
                break;
            }
            end += 1;
        }
        let batch = &paths[start..end];
        let staged = load_patch_batch(repo_path, batch, true)?;
        let unstaged = load_patch_batch(repo_path, batch, false)?;
        if let (Some(staged), Some(unstaged)) = (staged, unstaged) {
            for (path, patch) in staged.into_iter().chain(unstaged) {
                let diff: &mut String = diffs.entry(path).or_default();
                if !diff.is_empty() {
                    diff.push('\n');
                }
                diff.push_str(&patch);
            }
        } else {
            // A type change or diff configuration can emit multiple patch
            // sections for one raw entry. Resolve those paths individually.
            for path in batch {
                diffs.insert(*path, load_selected_file_diff(repo_path, path)?);
            }
        }
        start = end;
    }
    Ok(diffs)
}

fn load_patch_batch<'a>(
    repo_path: &str,
    paths: &[&'a str],
    staged: bool,
) -> Result<Option<HashMap<&'a str, String>>, String> {
    let mut args = vec![
        "--literal-pathspecs", "diff", "--raw", "--patch", "-z", "--no-renames",
        "--unified=3", "--no-color", "--no-ext-diff", "--no-textconv",
    ];
    if staged {
        args.push("--cached");
    }
    args.push("--");
    args.extend(paths.iter().copied());
    let output = run_git_raw(repo_path, &args)?;
    if output.is_empty() {
        return Ok(Some(HashMap::new()));
    }
    let Some((raw, patch)) = output.split_once("\0\0") else {
        return Ok(None);
    };
    let raw_fields: Vec<_> = raw.split('\0').collect();
    if raw_fields.len() % 2 != 0 || !patch.starts_with("diff --git ") {
        return Ok(None);
    }
    let patch_starts: Vec<_> = std::iter::once(0)
        .chain(patch.match_indices("\ndiff --git ").map(|(index, _)| index + 1))
        .chain(std::iter::once(patch.len()))
        .collect();
    if patch_starts.len() != raw_fields.len() / 2 + 1 {
        return Ok(None);
    }
    let path_set: HashSet<_> = paths.iter().copied().collect();
    let mut diffs = HashMap::new();
    for (fields, bounds) in raw_fields.chunks_exact(2).zip(patch_starts.windows(2)) {
        let Some(&path) = path_set.get(fields[1]) else {
            return Ok(None);
        };
        if !fields[0].starts_with(':') || diffs.contains_key(path) {
            return Ok(None);
        }
        diffs.insert(path, patch[bounds[0]..bounds[1]].to_string());
    }
    Ok(Some(diffs))
}

pub fn load_file_stats(repo_path: &str) -> Result<Vec<GitFileStat>, String> {
    load_file_stats_for_paths(repo_path, None)
}

pub(crate) fn load_file_stats_for_paths(repo_path: &str, worktree_paths: Option<&[&str]>) -> Result<Vec<GitFileStat>, String> {
    if run_git(repo_path, &["rev-parse", "--verify", "HEAD"]).is_err() {
        return Ok(vec![]);
    }

    let unstaged_raw = worktree_diff(repo_path, &["--numstat"], worktree_paths)?;
    // Keep the complete, index-only comparison so rename/copy pairs stay intact.
    let staged_raw = run_git_raw(repo_path, &["diff", "--cached", "--no-relative", "--numstat", "-z", "--no-ext-diff", "--no-textconv", "--"])?;

    let mut stats = parse_numstat(&unstaged_raw);
    stats.extend(parse_numstat(&staged_raw));

    stats.sort_by(|left, right| left.path.cmp(&right.path));
    stats.dedup_by(|left, right| {
        if left.path != right.path {
            return false;
        }

        right.added = merge_line_count(left.added, right.added);
        right.removed = merge_line_count(left.removed, right.removed);
        true
    });

    Ok(stats)
}

fn merge_line_count(left: Option<usize>, right: Option<usize>) -> Option<usize> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left + right),
        (Some(value), None) | (None, Some(value)) => Some(value),
        (None, None) => None,
    }
}

fn parse_numstat(output: &str) -> Vec<GitFileStat> {
    let mut stats = Vec::new();
    let mut records = output.split_terminator('\0');
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, '\t');
        let (Some(added), Some(removed), Some(mut path)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        if path.is_empty() {
            // A rename or copy stores both paths separately, old path first.
            let Some(destination) = records.nth(1) else {
                break;
            };
            path = destination;
        }
        stats.push(GitFileStat {
            path: path.to_string(),
            added: added.parse().ok(),
            removed: removed.parse().ok(),
        });
    }
    stats
}

fn load_selected_file_diff_with_context(
    repo_path: &str,
    file_path: &str,
    full_context: bool,
) -> Result<String, String> {
    let unified = if full_context {
        "--unified=2147483647"
    } else {
        "--unified=3"
    };
    let unstaged = run_git_raw(
        repo_path,
        &["--literal-pathspecs", "diff", unified, "--no-color", "--no-ext-diff", "--no-textconv", "--", file_path],
    )?;
    let staged = staged_file_diff(repo_path, file_path, unified)?;
    let mut result = String::new();

    if !staged.trim().is_empty() {
        result.push_str(&staged);
    }

    if !unstaged.trim().is_empty() {
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(&unstaged);
    }

    if result.trim().is_empty() {
        let untracked = run_git_raw(
            repo_path,
            &["--literal-pathspecs", "ls-files", "--others", "--exclude-standard", "-z", "--", file_path],
        )?;
        if !untracked.split('\0').any(|path| path == file_path) {
            return Ok(String::new());
        }
        return load_untracked_file_diff(repo_path, file_path, unified);
    }

    Ok(result)
}

pub(crate) fn load_untracked_file_diff(
    repo_path: &str,
    file_path: &str,
    unified: &str,
) -> Result<String, String> {
    let mut command = git_command(repo_path);
    command.args([
            "diff",
            "--no-index",
            unified,
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--",
            "/dev/null",
            file_path,
        ]);
    let output = run_command_with_timeout(command, DEFAULT_GIT_COMMAND_TIMEOUT, "git diff --no-index")?;

    if output.status.success() || output.status.code() == Some(1) {
        return Ok(String::from_utf8_lossy(&output.stdout).to_string());
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if stderr.is_empty() {
        format!("git diff --no-index 执行失败: {}", file_path)
    } else {
        stderr
    })
}
