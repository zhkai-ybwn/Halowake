use crate::commands::project_models::{LuminaProjectConfig, ProjectCommandConfig};
use serde_json::to_string_pretty;
use std::{fs, io::{self, Write}, path::{Path, PathBuf}};

pub const CONFIG_NOT_FOUND: &str = "CONFIG_NOT_FOUND";
pub const CONFIG_INVALID: &str = "CONFIG_INVALID";
pub const COMMAND_INVALID: &str = "COMMAND_INVALID";

pub fn config_path(project_path: &str) -> PathBuf {
    Path::new(project_path).join(".lumina").join("project.json")
}

#[derive(serde::Serialize)]
pub struct ProjectConfigSnapshot {
    pub config: LuminaProjectConfig,
    pub revision: String,
}

const CONFLICT: &str = "CONFIG_CONFLICT: 项目配置已变化。请保留草稿，重新加载并核对后再保存。";

fn revision(bytes: Option<&[u8]>) -> String {
    match bytes {
        None => "absent".into(),
        Some(bytes) => ring::digest::digest(&ring::digest::SHA256, bytes)
            .as_ref().iter().map(|byte| format!("{byte:02x}")).collect(),
    }
}

fn read_bytes(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{CONFIG_INVALID}: 读取 project.json 失败: {error}")),
    }
}

fn parse_config(bytes: &[u8]) -> Result<LuminaProjectConfig, String> {
    let mut config: LuminaProjectConfig = serde_json::from_slice(bytes)
        .map_err(|error| format!("{CONFIG_INVALID}: project.json 不是合法配置: {error}"))?;
    migrate_config(&mut config)?;
    validate_config(&config)?;
    Ok(config)
}

fn recovery_pending(backup: &Path) -> String {
    format!("CONFIG_RECOVERY_REQUIRED: 存在尚未确认的配置副本 {}，已暂停覆盖。请先核对副本与 project.json。", backup.display())
}

fn read_for_edit(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let backup = path.with_extension("json.bak");
    if backup.try_exists().map_err(|e| e.to_string())? {
        return Err(recovery_pending(&backup));
    }
    let original = read_bytes(path)?;
    if original.is_none() {
        let old_temp = path.with_extension("json.tmp");
        if old_temp.try_exists().map_err(|e| e.to_string())? {
            return Err(recovery_pending(&old_temp));
        }
    }
    Ok(original)
}

pub fn read_project_config_snapshot(project_path: &str) -> Result<ProjectConfigSnapshot, String> {
    let bytes = read_for_edit(&config_path(project_path))?;
    let config = bytes.as_deref().map(parse_config).transpose()?.unwrap_or_default();
    Ok(ProjectConfigSnapshot { config, revision: revision(bytes.as_deref()) })
}

pub fn read_project_config(project_path: &str) -> Result<LuminaProjectConfig, String> {
    read_project_config_snapshot(project_path).map(|snapshot| snapshot.config)
}

fn migrate_config(config: &mut LuminaProjectConfig) -> Result<(), String> {
    match config.schema_version {
        1 => {
            if config.defaults.command_id.is_none() {
                config.defaults.command_id = config.defaults.legacy_service_command_id.take();
            }
            config.schema_version = 2;
            Ok(())
        }
        2 => {
            if config.defaults.command_id.is_none() {
                config.defaults.command_id = config.defaults.legacy_service_command_id.take();
            } else {
                config.defaults.legacy_service_command_id = None;
            }
            Ok(())
        }
        version => Err(format!("{CONFIG_INVALID}: 不支持的 schemaVersion {version}")),
    }
}

pub fn validate_config(config: &LuminaProjectConfig) -> Result<(), String> {
    if config.schema_version != 2 {
        return Err(format!("{CONFIG_INVALID}: 不支持的 schemaVersion {}", config.schema_version));
    }
    let mut ids = std::collections::HashSet::new();
    for command in &config.commands {
        let id = command.id();
        if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.')) {
            return Err(format!("{COMMAND_INVALID}: 非法 command id: {id}"));
        }
        if !ids.insert(id.to_string()) {
            return Err(format!("{COMMAND_INVALID}: command id 重复: {id}"));
        }
        if command.common().name.trim().is_empty() {
            return Err(format!("{COMMAND_INVALID}: command {id} 缺少名称"));
        }
        match command {
            crate::commands::project_models::ProjectCommandConfig::PythonModule { module, .. }
                if module.trim().is_empty() => return Err(format!("{COMMAND_INVALID}: command {id} 缺少 module")),
            _ => {}
        }
    }
    if let Some(default_id) = &config.defaults.command_id {
        let configured = config.commands.iter().any(|command| command.id() == default_id);
        let package_script = default_id.strip_prefix("package:").is_some_and(|name| {
            !name.is_empty() && name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':'))
        });
        if !configured && !package_script {
            return Err(format!("{COMMAND_INVALID}: 默认 command 不存在: {default_id}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_preserves_the_only_recoverable_config_and_blocks_default_overwrite() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_str().unwrap();
        let path = config_path(root);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let backup = path.with_extension("json.bak");
        let original = br#"{"schemaVersion":2,"name":"keep"}"#;
        fs::write(&backup, original).unwrap();
        assert!(read_project_config(root).is_err());
        assert!(save_project_config(root, &LuminaProjectConfig::default(), "absent").is_err());
        assert_eq!(fs::read(&backup).unwrap(), original);
        assert!(!path.exists());
    }

    #[test]
    fn invalid_existing_config_cannot_be_silently_overwritten() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_str().unwrap();
        let path = config_path(root);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"incomplete").unwrap();
        assert!(save_project_config(root, &LuminaProjectConfig::default(), "absent").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"incomplete");
    }

    fn named(name: &str) -> LuminaProjectConfig {
        LuminaProjectConfig { name: Some(name.into()), ..LuminaProjectConfig::default() }
    }

    #[test]
    fn two_editors_cannot_overwrite_a_newer_revision_or_a_concurrent_first_save() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        for round in ["new", "existing"] {
            let before = read_project_config_snapshot(root).unwrap();
            let barrier = std::sync::Barrier::new(2);
            let write = |suffix: &str| {
                let name = format!("{round}-{suffix}");
                barrier.wait();
                save_project_config(root, &named(&name), &before.revision).map(|rev| (name, rev))
            };
            let results = std::thread::scope(|scope| {
                let a = scope.spawn(|| write("a"));
                let b = scope.spawn(|| write("b"));
                [a.join().unwrap(), b.join().unwrap()]
            });
            let mut winners = results.into_iter().flatten();
            let (name, rev) = winners.next().expect("one successful writer");
            assert!(winners.next().is_none());
            let after = read_project_config_snapshot(root).unwrap();
            assert_eq!(after.revision, rev);
            assert_eq!(after.config.name.as_deref(), Some(name.as_str()));
            assert!(save_project_config(root, &named("stale"), &before.revision)
                .unwrap_err().contains("CONFIG_CONFLICT"));
            assert_eq!(read_project_config_snapshot(root).unwrap().revision, rev);
            assert_eq!(fs::read_dir(config_path(root).parent().unwrap()).unwrap().count(), 1);
        }
    }

    #[test]
    fn temp_failure_replacement_failure_and_verified_restore_keep_the_last_success() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let rev = save_project_config(root, &named("origin"), "absent").unwrap();
        let path = config_path(root);
        let original = fs::read(&path).unwrap();
        for fail in [SaveStage::Write, SaveStage::Replace, SaveStage::Restore] {
            let error = save_with(root, &named("new"), &rev, |stage, target| {
                if fail == SaveStage::Restore && stage == SaveStage::Replace {
                    fs::rename(target, dir.path().join("interrupted")).unwrap();
                    return Err("replacement interrupted".into());
                }
                if stage == fail && fail != SaveStage::Restore { return Err("I/O error".into()); }
                Ok(())
            }).unwrap_err();
            assert_eq!(error.contains("已回读并核验"), fail != SaveStage::Write);
            assert_eq!(fs::read(&path).unwrap(), original);
            assert!(!path.with_extension("json.bak").exists());
        }
        assert!(save_project_config(root, &named("retry"), &rev).is_ok());
    }

    #[test]
    fn recheck_distinguishes_valid_edits_from_loss_of_the_only_good_copy() {
        enum Change { Valid, Missing, Corrupt, Unreadable }
        for change in [Change::Valid, Change::Missing, Change::Corrupt, Change::Unreadable] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().to_str().unwrap();
            let rev = save_project_config(root, &named("origin"), "absent").unwrap();
            let path = config_path(root);
            let backup = path.with_extension("json.bak");
            let original = fs::read(&path).unwrap();
            let external = serde_json::to_vec(&named("external")).unwrap();
            let error = save_with(root, &named("new"), &rev, |stage, target| {
                if stage == SaveStage::Recheck {
                    match change {
                        Change::Valid => fs::write(target, &external).unwrap(),
                        Change::Missing => fs::rename(target, dir.path().join("moved")).unwrap(),
                        Change::Corrupt => fs::write(target, b"incomplete").unwrap(),
                        Change::Unreadable => return Err("read failed".into()),
                    }
                }
                Ok(())
            }).unwrap_err();
            if matches!(change, Change::Valid) {
                assert!(error.contains("CONFIG_CONFLICT"));
                assert_eq!(fs::read(&path).unwrap(), external);
                assert!(!backup.exists());
                continue;
            }
            assert!(error.contains("CONFIG_RECOVERY_REQUIRED") && error.contains("project.json.bak"), "{error}");
            assert_eq!(fs::read(&backup).unwrap(), original);
            assert!(read_project_config_snapshot(root).is_err());
            assert!(save_project_config(root, &named("later"), "absent").is_err());
            match change {
                Change::Missing => assert!(!path.exists()),
                Change::Corrupt => assert_eq!(fs::read(&path).unwrap(), b"incomplete"),
                Change::Unreadable => assert_eq!(fs::read(&path).unwrap(), original),
                Change::Valid => unreachable!(),
            }
        }
    }

    #[test]
    fn failed_restore_or_unexpected_readback_keeps_backup_and_blocks_later_writers() {
        for fail in [SaveStage::Restore, SaveStage::Verify] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().to_str().unwrap();
            let rev = save_project_config(root, &named("origin"), "absent").unwrap();
            let path = config_path(root);
            let original = fs::read(&path).unwrap();
            let error = save_with(root, &named("new"), &rev, |stage, target| {
                if fail == SaveStage::Restore && stage == SaveStage::Replace {
                    fs::rename(target, dir.path().join("interrupted")).unwrap();
                    return Err("replacement failed".into());
                }
                if stage == SaveStage::Restore { return Err("restore failed".into()); }
                if stage == SaveStage::Verify { fs::write(target, "external edit").unwrap(); }
                Ok(())
            }).unwrap_err();
            assert!(error.contains("CONFIG_RECOVERY_REQUIRED") && error.contains("project.json.bak"));
            assert!(!error.contains("已恢复"));
            assert!(save_project_config(root, &named("later"), &rev).is_err());
            assert!(read_project_config_snapshot(root).is_err());
            assert_eq!(fs::read(path.with_extension("json.bak")).unwrap(), original);
            if fail == SaveStage::Verify {
                assert_eq!(fs::read(&path).unwrap(), b"external edit");
            } else {
                assert!(!path.exists());
            }
        }
    }

    #[test]
    fn command_config_does_not_require_runtime_revision() {
        let config: LuminaProjectConfig = serde_json::from_str(r#"{
            "schemaVersion": 2,
            "commands": [{
                "id": "api",
                "name": "API",
                "executor": "python-module",
                "module": "uvicorn",
                "args": ["app:app"]
            }]
        }"#).expect("parse project config without configRevision");

        validate_config(&config).expect("validate config");
        assert_eq!(config.commands[0].id(), "api");
    }

    #[test]
    fn v1_default_service_is_migrated_to_a_regular_default_command() {
        let mut config: LuminaProjectConfig = serde_json::from_str(r#"{
            "schemaVersion": 1,
            "commands": [{
                "id": "build",
                "name": "Build",
                "kind": "task",
                "executor": "powershell",
                "script": "build.ps1"
            }],
            "defaults": { "serviceCommandId": "build" }
        }"#).expect("parse project config");

        migrate_config(&mut config).expect("migrate v1 config");
        validate_config(&config).expect("allow any command as default");
        assert_eq!(config.schema_version, 2);
        assert_eq!(config.defaults.command_id.as_deref(), Some("build"));
        assert!(config.defaults.legacy_service_command_id.is_none());
    }
}

fn write_checked_temp(directory: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile, String> {
    let mut tmp = tempfile::Builder::new().prefix(".project-").suffix(".tmp")
        .tempfile_in(directory).map_err(|e| e.to_string())?;
    tmp.write_all(bytes).and_then(|_| tmp.as_file().sync_all()).map_err(|e| e.to_string())?;
    verify_config(tmp.path(), bytes)?;
    Ok(tmp)
}

fn verify_config(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let found = fs::read(path).map_err(|e| e.to_string())?;
    if found != bytes {
        return Err("配置回读内容与预期不一致。".into());
    }
    parse_config(&found).map(|_| ())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SaveStage {
    Write,
    Recheck,
    Replace,
    Restore,
    Verify,
}

pub fn save_project_config(
    project_path: &str,
    config: &LuminaProjectConfig,
    expected_revision: &str,
) -> Result<String, String> {
    save_with(project_path, config, expected_revision, |_, _| Ok(()))
}

fn save_with(
    project_path: &str,
    config: &LuminaProjectConfig,
    expected_revision: &str,
    check: impl Fn(SaveStage, &Path) -> Result<(), String>,
) -> Result<String, String> {
    let mut config = config.clone();
    migrate_config(&mut config)?;
    validate_config(&config)?;
    validate_config_paths(project_path, &config)?;
    let path = config_path(project_path);
    let directory = path.parent().ok_or("找不到配置目录。")?;
    let original = read_for_edit(&path)?;
    if let Some(bytes) = original.as_deref() {
        parse_config(bytes)?;
    }
    if revision(original.as_deref()) != expected_revision {
        return Err(CONFLICT.into());
    }
    fs::create_dir_all(directory).map_err(|error| format!("保存配置失败: {error}"))?;
    let encoded = format!("{}\n", to_string_pretty(&config).map_err(|error| format!("保存配置失败: {error}"))?);
    let bytes = encoded.as_bytes();
    check(SaveStage::Write, &path)?;
    let candidate = write_checked_temp(directory, bytes)?;
    let Some(original) = original else {
        check(SaveStage::Replace, &path)?;
        candidate.persist_noclobber(&path).map_err(|e| {
            if e.error.kind() == io::ErrorKind::AlreadyExists { CONFLICT.into() } else { e.error.to_string() }
        })?;
        verify_config(&path, bytes)?;
        return Ok(revision(Some(bytes)));
    };

    // Atomically reserve this project across instances. Never repurpose a
    // recovery file from an earlier writer. The original stays readable until
    // atomic replacement and the backup remains until a verified read-back.
    let backup = path.with_extension("json.bak");
    write_checked_temp(directory, &original)?.persist_noclobber(&backup)
        .map_err(|e| if e.error.kind() == io::ErrorKind::AlreadyExists {
            recovery_pending(&backup)
        } else {
            format!("创建配置副本失败，未替换原配置。{}", e.error)
        })?;
    let release_backup = || {
        verify_config(&backup, &original).and_then(|_| fs::remove_file(&backup).map_err(|e| e.to_string()))
            .map_err(|e| format!("{} {e}", recovery_pending(&backup)))
    };
    // Keep the last verified copy if the original vanished or became unreadable.
    match check(SaveStage::Recheck, &path).and_then(|_| read_bytes(&path)) {
        Ok(Some(current)) if current == original => (),
        Ok(Some(current)) if parse_config(&current).is_ok() => {
            release_backup()?;
            return Err(CONFLICT.into());
        }
        Err(error) => return Err(format!("{} {error}", recovery_pending(&backup))),
        _ => return Err(recovery_pending(&backup)),
    }
    let publish = check(SaveStage::Replace, &path)
        .and_then(|_| candidate.persist(&path).map(|_| ()).map_err(|e| e.error.to_string()))
        .and_then(|_| check(SaveStage::Verify, &path))
        .and_then(|_| verify_config(&path, bytes));
    if let Err(error) = publish {
        let recover = || -> Result<(), String> {
            verify_config(&backup, &original)?;
            match read_bytes(&path)? {
                Some(current) if current == original => (),
                Some(_) => return Err("配置内容已变动，未覆盖当前文件。".into()),
                None => {
                    check(SaveStage::Restore, &path)?;
                    write_checked_temp(directory, &original)?.persist_noclobber(&path)
                        .map_err(|e| e.error.to_string())?;
                }
            }
            verify_config(&path, &original)
        };
        if let Err(reason) = recover() {
            return Err(format!("{} 保存失败：{error}。无法确认恢复：{reason}", recovery_pending(&backup)));
        }
        release_backup()?;
        return Err(format!("保存失败，已回读并核验原配置。{error}"));
    }
    release_backup()?;
    Ok(revision(Some(bytes)))
}

fn validate_config_paths(project_path: &str, config: &LuminaProjectConfig) -> Result<(), String> {
    let root = Path::new(project_path).canonicalize().map_err(|error| format!("WORKING_DIRECTORY_INVALID: {error}"))?;
    validate_inside(&root, config.working_directory.as_deref().unwrap_or("."), true)?;
    for command in &config.commands {
        validate_inside(&root, command.common().working_directory.as_deref().unwrap_or(config.working_directory.as_deref().unwrap_or(".")), true)?;
        match command {
            ProjectCommandConfig::Python { script, .. }
            | ProjectCommandConfig::Cmd { script, .. }
            | ProjectCommandConfig::Powershell { script, .. } => validate_inside(&root, script, false)?,
            ProjectCommandConfig::PythonModule { .. } | ProjectCommandConfig::PackageScript { .. } => {}
        }
    }
    if let Some(runtime) = &config.runtimes.python {
        let value = Path::new(&runtime.interpreter);
        if value.is_absolute() && !value.is_file() {
            return Err("EXECUTOR_UNAVAILABLE: Python 解释器不存在。".to_string());
        }
        if !value.is_absolute() && (runtime.interpreter.contains('/') || runtime.interpreter.contains('\\')) && !root.join(value).is_file() {
            return Err("EXECUTOR_UNAVAILABLE: Python 解释器不存在。".to_string());
        }
    }
    Ok(())
}

fn validate_inside(root: &Path, value: &str, directory: bool) -> Result<(), String> {
    let resolved = root.join(value).canonicalize().map_err(|error| format!("COMMAND_INVALID: 路径 {value} 无效: {error}"))?;
    if !resolved.starts_with(root) { return Err("SCRIPT_OUTSIDE_PROJECT: 路径必须位于项目目录内。".to_string()); }
    if directory && !resolved.is_dir() { return Err("WORKING_DIRECTORY_INVALID: 工作目录不存在。".to_string()); }
    if !directory && !resolved.is_file() { return Err("COMMAND_INVALID: 脚本文件不存在。".to_string()); }
    Ok(())
}
