//! Prepare a path-limited commit without exposing a reset index to other Git clients.
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::process::{git_command, run_command_with_timeout, run_git, run_git_raw, run_git_with_paths, DEFAULT_GIT_COMMAND_TIMEOUT};

#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct Base {
    branch: String,
    head: Option<String>,
}

impl Base {
    fn read(repo: &str) -> Result<Self, String> {
        let branch = run_git(repo, &["branch", "--show-current"])?;
        let mut cmd = git_command(repo);
        cmd.args(["rev-parse", "--quiet", "--verify", "HEAD"]);
        let out = run_command_with_timeout(cmd, DEFAULT_GIT_COMMAND_TIMEOUT, "git rev-parse HEAD")?;
        let head = match out.status.code() {
            Some(0) => Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()),
            Some(1) if !branch.is_empty() => None,
            _ => return Err("无法核实当前提交，已停止操作。".into()),
        };
        Ok(Self { branch, head })
    }
}

#[derive(Serialize, Deserialize)]
struct Pending {
    base: Base,
    tree: String,
    selected_entries: Vec<u8>,
}

fn read_index(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("读取 Git 暂存区失败: {e}")),
    }
}

// Keep the recovery record free of paths and file contents. A changed entry
// on a selected path is an external edit, never something to overwrite.
fn selected_entries(repo: &str, paths: &HashSet<&str>) -> Result<Vec<u8>, String> {
    let entries = run_git_raw(repo, &["ls-files", "--stage", "-z"])?;
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    for entry in entries.split_terminator('\0') {
        let (_, path) = entry.split_once('\t').ok_or("无法读取暂存条目。")?;
        if paths.contains(path) {
            digest.update(entry.as_bytes());
            digest.update(&[0]);
        }
    }
    Ok(digest.finish().as_ref().to_vec())
}

fn index_path(repo: &str) -> Result<PathBuf, String> {
    let path = run_git(repo, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?;
    Ok(PathBuf::from(path))
}

// An OS lock, separate from Git's index.lock. Process death releases it.
// Never unlink the lock file while another process could have it open.
fn acquire(path: &Path) -> Result<File, String> {
    let mut opts = OpenOptions::new();
    opts.create(true).read(true).write(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0);
    }
    let file = opts.open(path.with_extension("halowake-commit.lock"))
        .map_err(|e| format!("仓库正在提交，或无法取得提交锁: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: file owns the live descriptor until the transaction ends.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(format!("无法取得提交锁: {}", io::Error::last_os_error()));
        }
    }
    Ok(file)
}

pub(super) struct Transaction<'a> {
    repo: &'a str,
    index: PathBuf,
    _guard: File,
    base: Base,
    original: Option<Vec<u8>>,
    _temp: tempfile::TempDir,
    pub(super) candidate: PathBuf,
}

fn recovery_path(index: &Path) -> PathBuf {
    index.with_extension("halowake-commit.json")
}

fn private_command(repo: &str, path: &Path) -> Command {
    let mut cmd = git_command(repo);
    cmd.env("GIT_INDEX_FILE", path);
    cmd
}

pub(super) fn raw_in(repo: &str, path: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = private_command(repo, path);
    cmd.args(args);
    let out = run_command_with_timeout(cmd, DEFAULT_GIT_COMMAND_TIMEOUT, "git private index")?;
    if !out.status.success() {
        return Err(format!("准备 Git 提交失败: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8(out.stdout).map_err(|_| "Git 路径编码无法安全识别，已停止提交。".into())
}

impl<'a> Transaction<'a> {
    pub(super) fn begin(repo: &'a str) -> Result<Option<Self>, String> {
        let index = index_path(repo)?;
        let guard = acquire(&index)?;
        if recover(repo, &index)? {
            return Ok(None);
        }
        let original = read_index(&index)?;
        let base = Base::read(repo)?;
        let temp = tempfile::Builder::new().prefix("halowake-index-")
            .tempdir_in(index.parent().ok_or("无法定位索引目录。")?).map_err(|e| e.to_string())?;
        let candidate = temp.path().join("candidate");
        raw_in(repo, &candidate, &["read-tree", base.head.as_deref().unwrap_or("--empty")])?;
        Ok(Some(Self { repo, index, _guard: guard, base, original, _temp: temp, candidate }))
    }

    pub(super) fn record(&self, paths: &HashSet<&str>) -> Result<(), String> {
        let tree = raw_in(self.repo, &self.candidate, &["write-tree"])?.trim().to_owned();
        let entries = selected_entries(self.repo, paths)?;
        if self.original != read_index(&self.index)? || self.base != Base::read(self.repo)? {
            return Err("提交前仓库或暂存区已变化，未创建提交。请刷新后重试。".into());
        }
        let state = Pending {
            base: Base { branch: self.base.branch.clone(), head: self.base.head.clone() },
            tree,
            selected_entries: entries,
        };
        let mut temp = tempfile::NamedTempFile::new_in(self._temp.path()).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut temp, &state).map_err(|e| e.to_string())?;
        temp.as_file().sync_all().map_err(|e| e.to_string())?;
        temp.persist_noclobber(recovery_path(&self.index)).map_err(|e| format!("无法保存提交恢复记录: {e}"))?;
        Ok(())
    }

    pub(super) fn finish(&self) -> Result<bool, String> {
        recover(self.repo, &self.index)
    }
}

pub(super) fn recover_if_needed(repo: &str) -> Result<(), String> {
    let index = index_path(repo)?;
    if recovery_path(&index).try_exists().map_err(|e| e.to_string())? {
        // An active transaction owns its recovery record.
        if let Ok(_guard) = acquire(&index) {
            recover(repo, &index)?;
        }
    }
    Ok(())
}

fn recover(repo: &str, index: &Path) -> Result<bool, String> {
    let record = recovery_path(index);
    let Some(bytes) = read_index(&record)? else { return Ok(false) };
    let pending: Pending = serde_json::from_slice(&bytes)
        .map_err(|_| "提交恢复记录无效，未改动暂存区。请先检查 HEAD 和索引。")?;
    let current = Base::read(repo)?;
    let clear = || fs::remove_file(&record).map_err(|e| format!("清除提交恢复记录失败: {e}"));
    if current == pending.base {
        clear()?;
        return Ok(false);
    }
    let Some(head) = current.head.as_deref() else {
        return Err("分支状态已改变，请检查 HEAD 和暂存区，勿重复提交。".into());
    };
    let identity = run_git(repo, &["show", "-s", "--no-show-signature", "--no-notes", "--format=%T %P", head])?;
    let expected = format!("{} {}", pending.tree, pending.base.head.as_deref().unwrap_or(""));
    if current.branch != pending.base.branch || identity != expected.trim() {
        clear()?;
        return Err("HEAD 已变化，提交的父版本、分支或内容与预期不符。已保留当前暂存区，请核对提交记录。".into());
    }
    let changed = run_git_raw(repo, &[
        "diff-tree", "--root", "--no-renames", "--no-commit-id", "--name-only", "-r", "-z", head, "--",
    ])?;
    let paths: HashSet<_> = changed.split_terminator('\0').collect();
    let original = read_index(index)?;
    if paths.is_empty() || pending.selected_entries != selected_entries(repo, &paths)? {
        clear()?;
        return Err("提交已生成，所选路径的暂存内容另有变化，未覆盖当前索引。请检查暂存区，不要重复提交。".into());
    }

    // Start with the latest real index so unrelated changes made by another
    // client while hooks were running survive. Publish only after a second
    // check under Git's normal lock, using a same-filesystem atomic rename.
    let dir = index.parent().ok_or("无法定位 Git 索引。")?;
    let temp = tempfile::Builder::new().prefix("halowake-sync-").tempdir_in(dir).map_err(|e| e.to_string())?;
    let merged = temp.path().join("index");
    if let Some(ref contents) = original {
        fs::write(&merged, contents).map_err(|e| e.to_string())?;
    }
    let out = run_git_with_paths(private_command(repo, &merged), &[
        "--literal-pathspecs", "reset", "--no-refresh", head, "--pathspec-from-file=-", "--pathspec-file-nul",
    ], paths.iter().copied(), DEFAULT_GIT_COMMAND_TIMEOUT)?;
    if !out.status.success() {
        return Err(format!("同步选中路径失败: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    if let Ok(metadata) = fs::metadata(index) {
        fs::set_permissions(&merged, metadata.permissions()).map_err(|e| e.to_string())?;
    }
    let mut lock_path = index.as_os_str().to_os_string();
    lock_path.push(".lock");
    let lock = PathBuf::from(lock_path);
    let handle = OpenOptions::new().write(true).create_new(true).open(&lock)
        .map_err(|e| format!("暂存区忙，请刷新以重试同步，勿重复提交: {e}"))?;
    drop(handle);
    let _lock = super::diff::IndexRefreshLock(lock);
    if read_index(index)? != original || Base::read(repo)? != current {
        return Err("同步时检测到其他修改，已保留当前暂存区，请刷新核对。".into());
    }
    OpenOptions::new().write(true).open(&merged).and_then(|file| file.sync_all()).map_err(|e| e.to_string())?;
    fs::rename(&merged, index).map_err(|e| format!("同步暂存区失败，请刷新重试: {e}"))?;
    clear()?;
    Ok(true)
}
