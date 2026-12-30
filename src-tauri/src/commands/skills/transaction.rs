//! Directory swaps and startup recovery use the same staging and backup paths.
//! Callers own the per-skill locks and validate the source before publishing.
use std::fs;
use std::path::{Path, PathBuf};

use super::{
    current_timestamp_millis, hash_skill_files, is_lock_owner_alive, read_managed_source,
    remove_dir_all_with_retry, SkillOpLock, BACKUP_DIR_PREFIX, OP_LOCK_PREFIX, STAGE_DIR_PREFIX,
    USER_BACKUP_DIR_PREFIX,
};

pub(super) struct SkillTransaction<'a> {
    parent: &'a Path,
    name: &'a str,
    stage: PathBuf,
    backup: PathBuf,
}

enum Operation {
    Install,
    Update,
}

impl<'a> SkillTransaction<'a> {
    pub(super) fn new(parent: &'a Path, name: &'a str) -> Self {
        Self {
            parent,
            name,
            stage: parent.join(format!("{STAGE_DIR_PREFIX}{name}")),
            backup: parent.join(format!("{BACKUP_DIR_PREFIX}{name}")),
        }
    }

    pub(super) fn stage(&self) -> &Path {
        &self.stage
    }

    pub(super) fn clear_stage(&self) {
        if self.stage.exists() {
            remove_dir_all_with_retry(&self.stage);
        }
    }

    fn replace(&self, target: &Path, operation: Operation) -> Result<(), String> {
        let (backup_failure, replace_failure) = match operation {
            Operation::Install => ("备份现有技能目录失败", "替换技能目标目录失败"),
            Operation::Update => ("备份当前技能失败", "替换技能失败"),
        };
        if self.backup.exists() {
            remove_dir_all_with_retry(&self.backup);
        }
        if let Err(error) = fs::rename(target, &self.backup) {
            self.clear_stage();
            return Err(format!("{backup_failure}: {error}"));
        }
        if let Err(error) = fs::rename(&self.stage, target) {
            // Leave a failed rollback's backup for the next recovery pass.
            let _ = fs::rename(&self.backup, target);
            self.clear_stage();
            return Err(format!("{replace_failure}: {error}"));
        }
        Ok(())
    }

    pub(super) fn publish_install(self, prepared: &Path, target: &Path) -> Result<(), String> {
        if prepared != self.stage {
            self.clear_stage();
            if let Err(error) = fs::rename(prepared, &self.stage) {
                remove_dir_all_with_retry(prepared);
                return Err(format!("准备技能暂存目录失败: {error}"));
            }
        }
        if target.exists() {
            self.replace(target, Operation::Install)?;
            remove_dir_all_with_retry(&self.backup);
        } else if let Err(error) = fs::rename(&self.stage, target) {
            self.clear_stage();
            return Err(format!("完成技能安装失败: {error}"));
        }
        Ok(())
    }

    pub(super) fn publish_update(
        self,
        target: &Path,
        keep_backup: bool,
    ) -> Result<Option<String>, String> {
        self.replace(target, Operation::Update)?;
        if !keep_backup {
            remove_dir_all_with_retry(&self.backup);
            return Ok(None);
        }
        let preserved = self.parent.join(format!(
            "{USER_BACKUP_DIR_PREFIX}{}-{}",
            self.name,
            current_timestamp_millis()
        ));
        let path = if fs::rename(&self.backup, &preserved).is_ok() {
            preserved
        } else {
            self.backup
        };
        Ok(Some(path.to_string_lossy().into_owned()))
    }
}

/// Scans `parent` for interrupted transactional skill operations (`.lumina-stage-<name>`,
/// `.lumina-backup-<name>`, `.lumina-op-lock.json.<name>`) and safely rolls back or cleans up
/// any operation whose owning process is no longer alive.
pub(crate) fn recover_interrupted_skill_ops_in_dir(parent: &Path) -> Result<usize, String> {
    if !parent.exists() || !parent.is_dir() {
        return Ok(0);
    }

    let entries: Vec<PathBuf> = fs::read_dir(parent)
        .map_err(|e| format!("读取技能目录失败: {e}"))?
        .filter_map(|e| e.ok().map(|item| item.path()))
        .collect();

    let mut candidate_names = std::collections::BTreeSet::new();
    for path in &entries {
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Some(name) = fname.strip_prefix(BACKUP_DIR_PREFIX) {
            if !name.is_empty() {
                candidate_names.insert(name.to_string());
            }
        } else if let Some(name) = fname.strip_prefix(STAGE_DIR_PREFIX) {
            if !name.is_empty() {
                candidate_names.insert(name.to_string());
            }
        } else if let Some(name) = fname.strip_prefix(OP_LOCK_PREFIX) {
            if !name.is_empty() {
                candidate_names.insert(name.to_string());
            }
        }
    }

    let mut actions = 0usize;
    for name in candidate_names {
        let lock_path = parent.join(format!("{OP_LOCK_PREFIX}{name}"));
        let SkillTransaction {
            stage: stage_path,
            backup: backup_path,
            ..
        } = SkillTransaction::new(parent, &name);
        let target_path = parent.join(&name);

        if lock_path.exists() {
            if let Ok(text) = fs::read_to_string(&lock_path) {
                if let Ok(lock_info) = serde_json::from_str::<SkillOpLock>(&text) {
                    if is_lock_owner_alive(&lock_info) {
                        // Active process still owns this operation; never interfere!
                        continue;
                    }
                }
            }
        }

        if backup_path.exists() && !target_path.exists() {
            // Interrupted after `target -> backup` and before `stage -> target`: restore backup!
            fs::rename(&backup_path, &target_path)
                .map_err(|e| format!("恢复技能备份 {} 失败: {e}", name))?;
            if stage_path.exists() {
                remove_dir_all_with_retry(&stage_path);
            }
            actions += 1;
        } else if backup_path.exists() && target_path.exists() {
            // Interrupted after `stage -> target`: verify target integrity
            let target_valid = target_path.join("SKILL.md").is_file()
                && read_managed_source(&target_path)
                    .map(|src| {
                        hash_skill_files(&target_path)
                            .map(|digest| digest == src.content_sha256)
                            .unwrap_or(false)
                    })
                    .unwrap_or(true);
            if target_valid {
                remove_dir_all_with_retry(&backup_path);
                if stage_path.exists() {
                    remove_dir_all_with_retry(&stage_path);
                }
                actions += 1;
            } else {
                remove_dir_all_with_retry(&target_path);
                fs::rename(&backup_path, &target_path)
                    .map_err(|e| format!("回滚损坏的技能目录 {} 失败: {e}", name))?;
                if stage_path.exists() {
                    remove_dir_all_with_retry(&stage_path);
                }
                actions += 1;
            }
        } else if stage_path.exists() {
            // Interrupted during staging before backup was created: remove stage, keep target untouched
            remove_dir_all_with_retry(&stage_path);
            actions += 1;
        }

        if lock_path.exists() {
            let _ = fs::remove_file(&lock_path);
            actions += 1;
        }
    }

    Ok(actions)
}
