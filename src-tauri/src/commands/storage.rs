use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub mod cleanup;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

// Serialize changes to retention and last-run time with the cleanup that uses them.
static SETTINGS_IO: std::sync::Mutex<()> = std::sync::Mutex::new(());

const STORAGE_SETTINGS_FILE: &str = "storage-settings.json";
const DEFAULT_RETENTION_DAYS: u32 = 90;
const CLEANUP_INTERVAL_MILLIS: u64 = 24 * 60 * 60 * 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSettings {
    pub auto_cleanup_enabled: bool,
    pub retention_days: u32,
    pub last_cleanup_at: Option<u64>,
}

impl Default for StorageSettings {
    fn default() -> Self {
        Self {
            auto_cleanup_enabled: true,
            retention_days: DEFAULT_RETENTION_DAYS,
            last_cleanup_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageOverview {
    pub configuration_bytes: u64,
    pub data_bytes: u64,
    pub cache_bytes: u64,
    pub log_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageCleanupResult {
    pub performed: bool,
    pub reclaimed_bytes: u64,
    pub deleted_files: u64,
    pub deleted_records: u64,
    pub failures: Vec<&'static str>,
    pub completed_at: Option<u64>,
    pub cutoff: Option<u64>,
}

fn storage_settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|error| format!("解析应用配置目录失败: {error}"))?
        .join(STORAGE_SETTINGS_FILE))
}

fn normalize_settings(mut settings: StorageSettings) -> StorageSettings {
    settings.retention_days = settings.retention_days.clamp(1, 3_650);
    settings
}

fn read_storage_settings(app: &AppHandle) -> Result<StorageSettings, String> {
    let path = storage_settings_path(app)?;
    if !path.exists() {
        return Ok(StorageSettings::default());
    }

    let content = fs::read_to_string(&path)
        .map_err(|error| format!("读取存储设置失败 {}: {error}", path.display()))?;
    let settings = serde_json::from_str::<StorageSettings>(&content)
        .map_err(|error| format!("存储设置文件不是合法 JSON {}: {error}", path.display()))?;
    Ok(normalize_settings(settings))
}

fn write_storage_settings(app: &AppHandle, settings: &StorageSettings) -> Result<(), String> {
    let path = storage_settings_path(app)?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("无法解析存储设置目录: {}", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("创建存储设置目录失败 {}: {error}", parent.display()))?;
    let content = serde_json::to_string_pretty(settings)
        .map_err(|error| format!("序列化存储设置失败: {error}"))?;
    fs::write(&path, content)
        .map_err(|error| format!("写入存储设置失败 {}: {error}", path.display()))
}

#[tauri::command]
pub async fn load_storage_settings(app: AppHandle) -> Result<StorageSettings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SETTINGS_IO.lock().map_err(|_| "存储设置不可用")?;
        read_storage_settings(&app)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn save_storage_settings(
    app: AppHandle,
    settings: StorageSettings,
) -> Result<StorageSettings, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SETTINGS_IO.lock().map_err(|_| "存储设置不可用")?;
        let mut settings = normalize_settings(settings);
        settings.last_cleanup_at = read_storage_settings(&app)?.last_cleanup_at;
        write_storage_settings(&app, &settings)?;
        Ok(settings)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_storage_overview(app: AppHandle) -> Result<StorageOverview, String> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| format!("解析应用配置目录失败: {error}"))?;
    let data_dir = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("解析应用数据目录失败: {error}"))?;
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|error| format!("解析应用缓存目录失败: {error}"))?;
    let log_dir = app
        .path()
        .app_log_dir()
        .map_err(|error| format!("解析应用日志目录失败: {error}"))?;

    // Only count Halowake-owned targets. Tauri may map config and data to the same
    // platform directory, so scanning their roots would double-count data.
    let configuration_bytes = ["ai-settings.json", STORAGE_SETTINGS_FILE]
        .iter()
        .map(|name| path_size(&config_dir.join(name)))
        .sum();
    let database_path = data_dir.join("lumina.db");
    let data_bytes = path_size(&database_path)
        + path_size(&data_dir.join("lumina.db-wal"))
        + path_size(&data_dir.join("lumina.db-shm"))
        + path_size(&data_dir.join("data"));
    let cache_bytes = path_size(&cache_dir.join("lumina"));
    let log_bytes = path_size(&log_dir);
    let total_bytes = configuration_bytes + data_bytes + cache_bytes + log_bytes;

    Ok(StorageOverview {
        configuration_bytes,
        data_bytes,
        cache_bytes,
        log_bytes,
        total_bytes,
    })
}

#[tauri::command]
pub async fn preview_storage_cleanup(app: AppHandle, scope: cleanup::Scope) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let settings = {
            let _guard = SETTINGS_IO.lock().map_err(|_| "存储设置不可用")?;
            read_storage_settings(&app)?
        };
        let paths = cleanup::Paths::from_app(&app)?;
        let db = app.state::<crate::storage::AppDatabase>();
        let plan = cleanup::Plan::preview(&db, &paths, scope, now_millis()?, settings.retention_days)?;
        let output = serde_json::to_value(&plan).map_err(|e| e.to_string())?;
        let pending = app.state::<cleanup::Pending>();
        *pending.0.lock().map_err(|_| "清理预览不可用")? = Some(plan);
        Ok(output)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn run_storage_cleanup(app: AppHandle, force: bool, token: Option<String>) -> Result<StorageCleanupResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SETTINGS_IO.lock().map_err(|_| "存储设置不可用")?;
        let mut settings = read_storage_settings(&app)?;
        let now = now_millis()?;
        if !force && (!settings.auto_cleanup_enabled
            || settings.last_cleanup_at.is_some_and(|last| now.saturating_sub(last) < CLEANUP_INTERVAL_MILLIS))
        {
            return Ok(skipped_cleanup());
        }
        let db = app.state::<crate::storage::AppDatabase>();
        let paths = cleanup::Paths::from_app(&app)?;
        let plan = if force {
            app.state::<cleanup::Pending>().take(token.as_deref(), now, &settings)?
        } else {
            cleanup::Plan::preview(&db, &paths, cleanup::Scope::Expired, now, settings.retention_days)?
        };
        let expired = plan.scope == cleanup::Scope::Expired;
        let mut result = plan.apply(&db,&paths)?;
        if expired && result.failures.is_empty() {
            settings.last_cleanup_at = Some(now);
            if write_storage_settings(&app, &settings).is_ok() {
                result.completed_at = Some(now);
            } else {
                result.failures.push("settings");
            }
        }
        Ok(result)
    }).await.map_err(|e| e.to_string())?
}

fn skipped_cleanup() -> StorageCleanupResult {
    StorageCleanupResult {
        performed: false,
        reclaimed_bytes: 0,
        deleted_files: 0,
        deleted_records: 0,
        failures: Vec::new(),
        completed_at: None,
        cutoff: None,
    }
}

fn now_millis() -> Result<u64, String> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("系统时间早于 Unix Epoch: {error}"))?
        .as_millis();
    u64::try_from(millis).map_err(|_| "系统时间超出支持范围。".to_string())
}

fn path_size(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if metadata.file_type().is_symlink() {
        return 0;
    }
    if metadata.is_file() {
        return metadata.len();
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| path_size(&entry.path()))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_retention_days_to_supported_range() {
        let low = normalize_settings(StorageSettings {
            retention_days: 0,
            ..StorageSettings::default()
        });
        let high = normalize_settings(StorageSettings {
            retention_days: 99_999,
            ..StorageSettings::default()
        });
        assert_eq!(low.retention_days, 1);
        assert_eq!(high.retention_days, 3_650);
    }

    fn cleanup_db(dir: &Path) -> (crate::storage::AppDatabase, cleanup::Paths) {
        let db = crate::storage::AppDatabase::from_path(dir.join("fixture.db"));
        let mut conn = db.connect().unwrap();
        crate::storage::migrations::run_migrations(&mut conn).unwrap();
        conn.execute_batch("
            INSERT INTO app_quota_accounts (id,account_json,updated_at) VALUES ('hidden','sensitive-fixture',7);
            INSERT INTO git_commit_history (id,repo_path,repo_name,title,created_at) VALUES
                ('old','/sandbox','sample','old',1), ('new','/sandbox','sample','new',172800000);
            INSERT INTO devdock_run_history (id,project_path,project_name,command_id,command_name,status,started_at)
                VALUES ('x','p','p','x','x','finished',10);
            INSERT INTO review_sessions (id,repo_root,diff_fingerprint,status,phase,budget_mode,model_id,selected_files_json,created_at,updated_at,expires_at,is_pinned) VALUES
                ('old','a','b','c','d','e','f','[]',1,1,2,0),('pinned','a','b','c','d','e','f','[]',1,1,2,1);
            INSERT INTO skill_install_history (skill_id,display_name,git_url,target_mode,status,message,created_at)
                VALUES ('x','test','fixture.invalid','home','ok','installed',1);
            INSERT INTO app_ai_settings VALUES ('main','{}',1);
        ").unwrap();
        let paths = cleanup::Paths { cache: dir.join("cache"), logs: dir.join("logs"), legacy: dir.join("ai-settings.json") };
        fs::create_dir(&paths.cache).unwrap();
        fs::create_dir(&paths.logs).unwrap();
        fs::write(paths.cache.join("cache.dat"), b"cache").unwrap();
        fs::write(paths.logs.join("app.log"), b"log").unwrap();
        fs::write(&paths.legacy, b"sensitive-fixture").unwrap();
        fs::write(dir.join("project.json"), b"user-file").unwrap();
        fs::write(dir.join("commit-prompt-debug.json"), b"user-debug").unwrap();
        (db, paths)
    }

    #[test]
    fn cleanup_token_is_short_lived_bound_to_retention_and_single_use() {
        let tmp = tempfile::tempdir().unwrap();
        let (db, paths) = cleanup_db(tmp.path());
        let pending = cleanup::Pending::default();
        let settings = StorageSettings::default();
        let now = 172800000;
        let plan = cleanup::Plan::preview(&db, &paths, cleanup::Scope::Accounts, now, settings.retention_days).unwrap();
        let token = plan.token.clone();
        *pending.0.lock().unwrap() = Some(plan);
        assert!(pending.take(None, now, &settings).is_err());
        assert!(pending.take(Some("wrong"), now, &settings).is_err());
        assert!(pending.take(Some(&token), now - 1, &settings).is_err());
        assert!(pending.take(Some(&token), now + 300_001, &settings).is_err());
        assert!(pending.take(Some(&token), now, &StorageSettings {
            retention_days: 7, ..settings.clone()
        }).is_err());
        assert!(pending.take(Some(&token), now, &settings).is_ok());
        assert!(pending.take(Some(&token), now, &settings).is_err());
    }

    #[test]
    fn cleanup_is_category_bound_redacted_and_does_not_delete_project_files() {
        use cleanup::{Plan, Scope};
        let tmp = tempfile::tempdir().unwrap();
        let (db, paths) = cleanup_db(tmp.path());
        let remaining = |table| db.connect().unwrap()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get::<_,i64>(0)).unwrap();
        let plan = Plan::preview(&db, &paths, Scope::Expired, 172800000, 1).unwrap();
        assert_eq!(plan.counts["git"], 1);
        assert_eq!(plan.counts["devdock"], 1);
        assert_eq!(plan.counts["reviews"], 1);
        assert_eq!(remaining("review_sessions"), 2);
        let result = plan.apply(&db, &paths).unwrap();
        assert_eq!(result.deleted_records, 3);
        assert_eq!(remaining("git_commit_history"), 1);
        assert_eq!(remaining("review_sessions"), 1);
        assert_eq!(remaining("app_quota_accounts"), 1);
        assert_eq!(remaining("skill_install_history"), 1);
        assert!(paths.legacy.exists());
        for (scope, table) in [(Scope::Accounts, "app_quota_accounts"), (Scope::Skills, "skill_install_history"), (Scope::Reviews, "review_sessions")] {
            let preview = Plan::preview(&db, &paths, scope, 172800000, 1).unwrap();
            let output = serde_json::to_string(&preview).unwrap();
            assert!(!output.contains("sensitive-fixture") && !output.contains("hidden"));
            assert_eq!(remaining(table), 1);
            assert_eq!(preview.apply(&db, &paths).unwrap().deleted_records, 1);
            assert_eq!(remaining(table), 0);
            assert_eq!(Plan::preview(&db, &paths, scope, 172800000, 1).unwrap().apply(&db, &paths).unwrap().deleted_records, 0);
        }
        let preview = Plan::preview(&db, &paths, Scope::LegacyModels, 172800000, 1).unwrap();
        assert_eq!(preview.apply(&db, &paths).unwrap().deleted_files, 1);
        assert_eq!(remaining("app_ai_settings"), 1);
        assert_eq!(fs::read(tmp.path().join("project.json")).unwrap(), b"user-file");
        assert_eq!(fs::read(tmp.path().join("commit-prompt-debug.json")).unwrap(), b"user-debug");
    }

    #[test]
    fn cleanup_rechecks_replacements_rolls_back_sql_failures_and_can_retry() {
        use cleanup::{Plan, Scope};
        let tmp = tempfile::tempdir().unwrap();
        let (db, paths) = cleanup_db(tmp.path());
        let inspect = |scope| Plan::preview(&db, &paths, scope, now_millis().unwrap() + 172800000, 1).unwrap();
        let old = inspect(Scope::Accounts);
        let conn = db.connect().unwrap();
        conn.execute_batch("UPDATE app_quota_accounts SET account_json='changed';").unwrap();
        assert!(old.apply(&db,&paths).is_err());
        assert_eq!(inspect(Scope::Accounts).counts["accounts"], 1);
        let legacy = inspect(Scope::LegacyModels);
        fs::write(&paths.legacy, b"replacement").unwrap();
        assert!(legacy.apply(&db,&paths).is_err());
        let expired = inspect(Scope::Expired);
        conn.execute_batch("CREATE TRIGGER fail_cleanup BEFORE DELETE ON devdock_run_history BEGIN SELECT RAISE(ABORT, 'test'); END;").unwrap();
        assert!(expired.apply(&db,&paths).is_err());
        assert_eq!(inspect(Scope::Expired).counts["git"], 2);
        assert!(paths.cache.join("cache.dat").exists());
        conn.execute_batch("DROP TRIGGER fail_cleanup;").unwrap();
        let res = inspect(Scope::Expired).apply(&db,&paths).unwrap();
        assert_eq!(res.deleted_files, 2);
        assert_eq!(res.reclaimed_bytes, 8);
        assert_eq!(fs::read(&paths.legacy).unwrap(), b"replacement");
    }
}
