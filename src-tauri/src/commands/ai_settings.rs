use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AiProviderType {
    OpenaiCompatible,
    Ollama,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiModelConfig {
    pub id: String,
    pub name: String,
    pub provider: AiProviderType,
    pub base_url: String,
    #[serde(default, alias = "apiKey", rename = "credentialRef", skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub model: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AiSettings {
    pub default_model_id: String,
    pub models: Vec<AiModelConfig>,
    pub task_model_map: HashMap<String, String>,
}

const AI_SETTINGS_FILE: &str = "ai-settings.json";

fn ai_settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| format!("解析应用配置目录失败: {}", e))?
        .join(AI_SETTINGS_FILE))
}

use crate::storage::{
    history_repository::{change_model_secret, matches_legacy, load_ai_settings_from_db, migrate_ai_settings_if_empty, save_ai_settings_to_db},
    AppDatabase,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedAiSettings {
    #[serde(serialize_with = "public_settings")]
    pub settings: Option<AiSettings>,
    pub legacy_warning: bool,
}

fn public_settings<S: serde::Serializer>(settings: &Option<AiSettings>, serializer: S) -> Result<S::Ok, S::Error> {
    let Some(settings) = settings else { return serializer.serialize_none() };
    let models: Vec<_> = settings.models.iter().map(|m| serde_json::json!({
        "id": m.id, "name": m.name, "provider": m.provider, "baseUrl": m.base_url,
        "model": m.model, "enabled": m.enabled, "hasApiKey": m.api_key.is_some()
    })).collect();
    serde_json::json!({
        "defaultModelId": settings.default_model_id, "models": models,
        "taskModelMap": settings.task_model_map,
    }).serialize(serializer)
}

#[tauri::command]
pub fn verify_legacy_ai_settings(database: tauri::State<'_, AppDatabase>, settings: AiSettings) -> Result<bool, String> {
    let Some(saved) = load_ai_settings_from_db(&database)? else { return Ok(false) };
    matches_legacy(&saved, &settings)
}

#[tauri::command]
pub fn set_model_secret(database: tauri::State<'_, AppDatabase>, id: String, provider: AiProviderType, base_url: String, secret: Option<String>) -> Result<(), String> {
    if secret.is_some() { crate::ai::model_endpoint(&base_url, "models")?; }
    change_model_secret(&database, &id, &provider, &base_url, secret.as_deref())
}

// Never accept an endpoint chosen separately from the credential owner.
pub(crate) fn resolve_model(db: &AppDatabase, mut request: crate::git::models::AiModelConfig) -> Result<crate::git::models::AiModelConfig, String> {
    let settings = load_ai_settings_from_db(db)?.ok_or("未找到模型设置。")?;
    let configured = settings.models.iter().find(|m| m.id == request.id && m.enabled && request.enabled
        && m.provider == request.provider && m.base_url == request.base_url && m.model == request.model
        && m.name == request.name && m.api_key.is_some() == request.has_api_key)
        .ok_or("模型或服务地址已变化，请重新确认。")?;
    crate::ai::model_endpoint(&configured.base_url, "models")?;
    request.api_key = configured.api_key.as_deref().map(crate::storage::secret_store::get).transpose()?;
    Ok(request)
}

#[tauri::command]
pub fn load_ai_settings(app: AppHandle) -> Result<LoadedAiSettings, String> {
    let db = app.try_state::<AppDatabase>().ok_or("应用数据库未初始化，未迁移 AI 设置。")?;
    load_settings_at(&db, &ai_settings_path(&app)?)
}

fn load_settings_at(db: &AppDatabase, path: &std::path::Path) -> Result<LoadedAiSettings, String> {
    let mut settings = load_ai_settings_from_db(db)?;
    let content = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(LoadedAiSettings { settings, legacy_warning: false }),
        Err(_) if settings.is_some() => return Ok(LoadedAiSettings { settings, legacy_warning: true }),
        Err(e) => return Err(format!("读取旧 AI 设置失败: {e}")),
    };
    let legacy = match serde_json::from_slice::<AiSettings>(&content) {
        Ok(value) => value,
        Err(_) if settings.is_some() => return Ok(LoadedAiSettings { settings, legacy_warning: true }),
        Err(_) => return Err("旧 AI 设置无法解析，已保留原文件。".into()),
    };
    if settings.is_none() {
        migrate_ai_settings_if_empty(db, &legacy)?;
        settings = load_ai_settings_from_db(db)?;
        if !matches_legacy(settings.as_ref().ok_or("未找到迁移记录。")?, &legacy)? { return Err("AI 设置回读不一致，已保留原文件。".into()); }
    }
    // Never discard a different legacy configuration or an externally changed file.
    let matches = settings.as_ref().is_some_and(|saved| matches_legacy(saved, &legacy).unwrap_or(false)) && fs::read(path).ok().as_ref() == Some(&content);
    let legacy_warning = !matches || fs::remove_file(path).is_err();
    Ok(LoadedAiSettings { settings, legacy_warning })
}

#[tauri::command]
pub fn save_ai_settings(app: AppHandle, settings: AiSettings, only_if_empty: Option<bool>) -> Result<(), String> {
    let db = app.try_state::<AppDatabase>().ok_or("应用数据库未初始化，AI 设置未保存。")?;
    if only_if_empty.unwrap_or(false) {
        migrate_ai_settings_if_empty(&db, &settings)
    } else {
        save_ai_settings_to_db(&db, &settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_configuration_is_not_lost_to_a_lock_invalid_json_or_failed_readback() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDatabase::from_path(dir.path().join("test.db"));
        let path = dir.path().join(AI_SETTINGS_FILE);
        let mut owner = db.connect().unwrap();
        crate::storage::migrations::run_migrations(&mut owner).unwrap();
        fs::write(&path, "{broken").unwrap();
        assert!(load_settings_at(&db, &path).is_err());
        assert!(load_ai_settings_from_db(&db).unwrap().is_none());
        let raw = r#"{"defaultModelId":"","models":[],"taskModelMap":{}}"#;
        fs::write(&path, raw).unwrap();
        owner.execute_batch("PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE;").unwrap();
        assert!(load_settings_at(&db, &path).is_err());
        owner.execute_batch("ROLLBACK;").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        assert!(load_ai_settings_from_db(&db).unwrap().is_none());
        owner.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TRIGGER break_readback AFTER INSERT ON app_ai_settings
            BEGIN UPDATE app_ai_settings SET settings_json = '{'; END;").unwrap();
        assert!(load_settings_at(&db, &path).is_err());
        assert!(load_ai_settings_from_db(&db).unwrap().is_none());
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        owner.execute_batch("DROP TRIGGER break_readback;").unwrap();
        assert!(load_settings_at(&db, &path).unwrap().settings.is_some());
        assert!(!path.exists());
    }

    #[test]
    fn unknown_legacy_fields_and_undecodable_secret_do_not_trigger_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDatabase::from_path(dir.path().join("test.db"));
        let path = dir.path().join(AI_SETTINGS_FILE);
        let mut conn = db.connect().unwrap();
        crate::storage::migrations::run_migrations(&mut conn).unwrap();
        let extra = r#"{"models":[],"taskModelMap":{},"defaultModelId":"","futureOption":true}"#;
        fs::write(&path, extra).unwrap();
        assert!(load_settings_at(&db, &path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), extra);
        assert!(load_ai_settings_from_db(&db).unwrap().is_none());
        let raw = r#"{"models":[{"id":"x","name":"x","provider":"ollama","model":"x","baseUrl":"http://localhost","enabled":true,"apiKey":"dpapi:v1:invalid"}],"taskModelMap":{},"defaultModelId":"x"}"#;
        conn.execute("INSERT INTO app_ai_settings(key,settings_json,updated_at) VALUES('main',?1,0)", [raw]).unwrap();
        let valid = r#"{"defaultModelId":"","models":[],"taskModelMap":{}}"#;
        fs::write(&path, valid).unwrap();
        assert!(load_settings_at(&db, &path).is_err());
        assert!(save_ai_settings_to_db(&db, &serde_json::from_str(valid).unwrap()).is_err());
        assert_eq!(conn.query_row("SELECT settings_json FROM app_ai_settings", [], |r| r.get::<_, String>(0)).unwrap(), raw);
        assert_eq!(fs::read_to_string(&path).unwrap(), valid);
    }

    #[test]
    fn ai_settings_only_clean_up_verified_copies_and_never_replace_a_main_record() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDatabase::from_path(dir.path().join("test.db"));
        let path = dir.path().join(AI_SETTINGS_FILE);
        let raw = r#"{"defaultModelId":"","models":[],"taskModelMap":{}}"#;
        fs::write(&path, raw).unwrap();
        assert!(load_settings_at(&db, &path).is_err()); // no table
        assert!(path.exists());
        crate::storage::migrations::run_migrations(&mut db.connect().unwrap()).unwrap();
        let loaded = load_settings_at(&db, &path).unwrap();
        assert!(!loaded.legacy_warning && !path.exists());
        let mut different = loaded.settings.unwrap();
        different.default_model_id = "other".into();
        assert!(migrate_ai_settings_if_empty(&db, &different).is_err());
        fs::write(&path, serde_json::to_vec(&different).unwrap()).unwrap();
        let loaded = load_settings_at(&db, &path).unwrap();
        assert!(loaded.legacy_warning && path.exists());
        assert!(loaded.settings.unwrap().default_model_id.is_empty());
        db.connect().unwrap().execute("UPDATE app_ai_settings SET settings_json = '{'", []).unwrap();
        assert!(load_settings_at(&db, &path).is_err());
        assert!(path.exists());
    }

    fn fixture() -> AiSettings {
        serde_json::from_value(serde_json::json!({
            "defaultModelId": "synthetic",
            "taskModelMap": {},
            "models": [{
                "id": "synthetic", "provider": "openai-compatible", "name": "Fixture",
                "baseUrl": "https://fixture.invalid/v1", "model": "fixture", "enabled": true,
                "apiKey": "synthetic-only-KEY-230"
            }]
        })).unwrap()
    }

    #[test]
    fn migrated_model_secrets_never_return_to_webviews_or_new_database_pages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(AI_SETTINGS_FILE);
        let db = AppDatabase::from_path(dir.path().join("test.db"));
        let mut conn = db.connect().unwrap();
        crate::storage::migrations::run_migrations(&mut conn).unwrap();
        let raw = serde_json::to_string(&fixture()).unwrap().replace("credentialRef", "apiKey");
        fs::write(&path, raw).unwrap();
        let public = serde_json::to_value(load_settings_at(&db, &path).unwrap()).unwrap();
        assert!(!public.to_string().contains("synthetic-only-KEY-230"));
        assert!(public["settings"]["models"][0].get("apiKey").is_none());
        assert_eq!(public["settings"]["models"][0]["hasApiKey"], true);
        assert!(!path.exists());
        assert_eq!(serde_json::to_value(load_settings_at(&db, &path).unwrap()).unwrap(), public);
        let raw: String = conn.query_row("SELECT settings_json FROM app_ai_settings WHERE key='main'", [], |row| row.get(0)).unwrap();
        assert!(raw.contains("vault:v1:") && !public.to_string().contains("vault:v1:"));
        for entry in fs::read_dir(dir.path()).unwrap() {
            let bytes = fs::read(entry.unwrap().path()).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains("synthetic-only-KEY-230"));
        }
    }

    #[test]
    fn blocked_credential_wal_is_retried_without_duplicate_vault_entries() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDatabase::from_path(dir.path().join("test.db"));
        let mut conn = db.connect().unwrap();
        crate::storage::migrations::run_migrations(&mut conn).unwrap();
        let raw = serde_json::to_string(&fixture()).unwrap().replace("credentialRef", "apiKey");
        conn.execute("INSERT INTO app_ai_settings VALUES ('main',?1,0)", [&raw]).unwrap();
        conn.execute_batch("BEGIN; SELECT * FROM app_ai_settings;").unwrap();
        assert!(load_ai_settings_from_db(&db).is_err());
        conn.execute_batch("ROLLBACK;").unwrap();
        let count = || conn.query_row("SELECT count(*) FROM app_ai_settings WHERE key='migrate-wal:v1'",
            [], |row| row.get::<_, i64>(0)).unwrap();
        assert_eq!(count(), 1);
        let reopened = AppDatabase::from_path(db.path().to_owned());
        let migrated = load_ai_settings_from_db(&reopened).unwrap().unwrap();
        assert_eq!(count(), 0);
        assert!(matches_legacy(&migrated, &fixture()).unwrap());
        assert_eq!(crate::storage::secret_store::platform::count(), 1);
        let secret = fixture().models[0].api_key.clone().unwrap();
        for file in [db.path().to_owned(), dir.path().join("test.db-wal")] {
            let contents = fs::read(file).unwrap();
            assert!(!contents.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
    }

    #[test]
    fn vault_migration_rotation_and_deletion_fail_closed_and_retry() {
        use crate::storage::secret_store::{self, platform::{LOCKED, count}};
        let dir = tempfile::tempdir().unwrap();
        let db = AppDatabase::from_path(dir.path().join("test.db"));
        let path = dir.path().join(AI_SETTINGS_FILE);
        let mut conn = db.connect().unwrap();
        crate::storage::migrations::run_migrations(&mut conn).unwrap();
        let original = serde_json::to_string(&fixture()).unwrap().replace("credentialRef", "apiKey");
        conn.execute("INSERT INTO app_ai_settings VALUES ('main',?1,0)", [&original]).unwrap();
        LOCKED.with(|v| v.set(true));
        let err = load_ai_settings_from_db(&db).err().unwrap();
        assert!(err.contains("CREDENTIAL_UNAVAILABLE") && !err.contains("synthetic-only"));
        assert_eq!(conn.query_row("SELECT settings_json FROM app_ai_settings", [], |r| r.get::<_, String>(0)).unwrap(), original);
        LOCKED.with(|v| v.set(false));
        let saved = load_ai_settings_from_db(&db).unwrap().unwrap();
        assert!(matches_legacy(&saved, &fixture()).unwrap());
        assert_eq!(count(), 1);
        let model = &saved.models[0];
        let reference = model.api_key.as_deref().unwrap();
        let update = |secret| change_model_secret(&db, &model.id, &model.provider, &model.base_url, secret);
        let request = |address: &str| serde_json::from_value(serde_json::json!({
            "id": model.id, "provider": model.provider, "baseUrl": address, "name": model.name,
            "model": model.model, "enabled": true, "hasApiKey": true, "apiKey": "ignored"
        })).unwrap();
        assert!(resolve_model(&db, request("https://other.invalid")).is_err());
        assert_eq!(resolve_model(&db, request(&model.base_url)).unwrap().api_key, fixture().models[0].api_key);
        let mut public = fixture();
        public.models[0].api_key = None;
        public.models[0].base_url = "https://other.invalid".into();
        assert!(save_ai_settings_to_db(&db, &public).is_err());
        assert!(save_ai_settings_to_db(&db, &saved).is_err());
        public.models[0].base_url.clone_from(&model.base_url);
        save_ai_settings_to_db(&db, &public).unwrap();
        conn.execute_batch("CREATE TRIGGER block_save BEFORE UPDATE ON app_ai_settings BEGIN SELECT RAISE(ABORT,'failed'); END;").unwrap();
        assert!(update(Some("replacement")).is_err());
        assert_eq!(count(), 1);
        assert!(secret_store::get(reference).is_ok());
        conn.execute_batch("DROP TRIGGER block_save").unwrap();
        update(Some("replacement")).unwrap();
        assert!(secret_store::get(reference).is_err());
        assert_eq!(count(), 1);
        assert_eq!(resolve_model(&db, request(&model.base_url)).unwrap().api_key.as_deref(), Some("replacement"));
        LOCKED.with(|v| v.set(true));
        assert!(update(None).is_err());
        assert!(load_settings_at(&db, &path).is_err());
        LOCKED.with(|v| v.set(false));
        let reopened = AppDatabase::from_path(db.path().to_owned());
        let current = load_ai_settings_from_db(&reopened).unwrap().unwrap();
        assert!(current.models[0].api_key.is_none());
        assert_eq!(count(), 0);
        update(Some("second")).unwrap();
        public.models.clear();
        save_ai_settings_to_db(&db, &public).unwrap();
        assert_eq!(count(), 0);
    }
}
