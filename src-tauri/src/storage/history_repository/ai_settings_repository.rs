use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use crate::commands::ai_settings::{AiProviderType, AiSettings};
use crate::storage::{secret_store as vault, AppDatabase};

const STALE: &str = "模型或服务地址已变化，请重新加载设置。";
const RETIRED: &str = "retired:v1:";

fn validate(settings: &AiSettings) -> Result<(), String> {
    let mut ids = HashSet::new();
    if settings.models.iter().any(|m| m.id.is_empty() || !ids.insert(&m.id)) {
        return Err("模型编号为空或重复。".into());
    }
    Ok(())
}

fn read(connection: &Connection) -> Result<Option<AiSettings>, String> {
    let raw: Option<String> = connection.query_row(
        "SELECT settings_json FROM app_ai_settings WHERE key = 'main'", [], |row| row.get(0)
    ).optional().map_err(|e| format!("读取 AI 设置失败: {e}"))?;
    let Some(json) = raw else { return Ok(None) };
    let settings: AiSettings = serde_json::from_str(&json).map_err(|_| "无法解析 AI 配置，请检查主记录。")?;
    validate(&settings)?;
    Ok(Some(settings))
}

fn references(settings: &AiSettings) -> impl Iterator<Item = &str> {
    settings.models.iter().filter_map(|m| m.api_key.as_deref()).filter(|s| vault::is_reference(s))
}

fn needs_migration(settings: &AiSettings) -> bool {
    settings.models.iter().any(|m| m.api_key.as_deref().is_some_and(|key| !vault::is_reference(key)))
}

// New entries are never substituted for a working credential before SQLite commits.
#[derive(Default)]
struct Pending(Vec<String>);

impl Pending {
    fn create(&mut self, value: &str) -> Result<String, String> {
        let reference = vault::create(value)?;
        self.0.push(reference.clone());
        Ok(reference)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        for reference in &self.0 {
            if vault::remove(reference).is_err() {
                log::warn!("An uncommitted credential could not be removed from the system store");
            }
        }
    }
}

fn import(settings: &mut AiSettings, pending: &mut Pending, from_db: bool) -> Result<(), String> {
    for model in &mut settings.models {
        let Some(value) = model.api_key.take() else { continue };
        if from_db && vault::is_reference(&value) {
            model.api_key = Some(value);
        } else if !value.is_empty() {
            model.api_key = Some(pending.create(&vault::decode_legacy(&value)?)?);
        }
    }
    Ok(())
}

// Deletion is retried on restart. Tombstones contain only random identifiers.
fn retire(connection: &Connection) -> Result<(), String> {
    let mut stmt = connection.prepare("SELECT key FROM app_ai_settings WHERE key GLOB 'retired:v1:*'")
        .map_err(|e| e.to_string())?;
    let keys = stmt.query_map([], |row| row.get::<_, String>(0)).map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    for key in keys {
        let reference = key.strip_prefix(RETIRED).ok_or(STALE)?;
        if read(connection)?.as_ref().is_some_and(|current| references(current).any(|r| r == reference)) {
            return Err("待移除的凭据仍在使用。".into());
        }
        vault::remove(reference)?;
        connection.execute("DELETE FROM app_ai_settings WHERE key=?1", [key]).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn transaction(db: &AppDatabase, change: impl FnOnce(Option<&AiSettings>, &mut Pending) -> Result<AiSettings, String>) -> Result<AiSettings, String> {
    let mut connection = db.connect()?;
    connection.execute_batch("PRAGMA secure_delete=ON;").map_err(|e| e.to_string())?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
    let current = read(&tx)?;
    let mut pending = Pending::default();
    let next = change(current.as_ref(), &mut pending)?;
    validate(&next)?;
    if needs_migration(&next) { return Err("禁止保存未保护的模型凭据。".into()); }
    let json = serde_json::to_string(&next).map_err(|_| "模型配置序列化失败。")?;
    tx.execute("INSERT INTO app_ai_settings (key, settings_json, updated_at)
        VALUES ('main', ?1, CAST(strftime('%s','now') AS INTEGER)*1000)
        ON CONFLICT(key) DO UPDATE SET settings_json=excluded.settings_json,updated_at=excluded.updated_at",
        params![json]).map_err(|e| format!("保存 AI 设置失败: {e}"))?;
    if read(&tx)?.as_ref() != Some(&next) { return Err("AI 设置回读核对失败，已取消本次保存。".into()); }
    let retained: HashSet<_> = references(&next).collect();
    if let Some(old) = &current {
        if needs_migration(old) {
            // Commit this marker with the replacement. A busy reader or crash must not skip the next checkpoint.
            tx.execute("INSERT OR IGNORE INTO app_ai_settings VALUES ('migrate-wal:v1','{}',0)", [])
                .map_err(|e| e.to_string())?;
        }
        for reference in references(old).filter(|r| !retained.contains(r)) {
            tx.execute("INSERT OR IGNORE INTO app_ai_settings VALUES (?1,'{}',0)", [format!("{RETIRED}{reference}")])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| format!("提交 AI 设置失败: {e}"))?;
    pending.0.clear();
    retire(&connection)?;
    Ok(next)
}

pub fn load_ai_settings_from_db(db: &AppDatabase) -> Result<Option<AiSettings>, String> {
    let connection = db.connect_read()?;
    retire(&connection)?;
    let Some(settings) = read(&connection)? else { return Ok(None) };
    if !needs_migration(&settings) {
        finish_migration(&connection)?;
        return Ok(Some(settings));
    }
    let current = transaction(db, |previous, pending| {
        let mut settings = previous.ok_or(STALE)?.clone();
        import(&mut settings, pending, true)?;
        Ok(settings)
    })?;
    finish_migration(&connection)?;
    Ok(Some(current))
}

fn finish_migration(connection: &Connection) -> Result<(), String> {
    let pending: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM app_ai_settings WHERE key='migrate-wal:v1')",
        [], |r| r.get(0),
    ).map_err(|e| e.to_string())?;
    if !pending { return Ok(()); }
    // Release old SQLite frames after upgrading a plaintext or DPAPI record.
    let busy: i64 = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if busy != 0 { return Err("旧设置日志仍被占用，请退出其他实例后重试。".into()); }
    connection.execute("DELETE FROM app_ai_settings WHERE key='migrate-wal:v1'", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_ai_settings_to_db(db: &AppDatabase, settings: &AiSettings) -> Result<(), String> {
    transaction(db, |current, _| {
        if current.is_some_and(needs_migration) { return Err(STALE.into()); }
        let mut next = settings.clone();
        for model in &mut next.models {
            if model.api_key.is_some() { return Err("请通过密钥专用入口保存。".into()); }
            if let Some(old) = current.and_then(|s| s.models.iter().find(|m| m.id == model.id)) {
                if old.api_key.is_some() && (old.base_url != model.base_url || old.provider != model.provider) {
                    return Err("切换模型服务前请先移除现有密钥。".into());
                }
                model.api_key.clone_from(&old.api_key);
            }
        }
        Ok(next)
    }).map(|_| ())
}

pub fn migrate_ai_settings_if_empty(db: &AppDatabase, settings: &AiSettings) -> Result<(), String> {
    transaction(db, |current, pending| {
        if current.is_some() { return Err("AI 主记录已存在，请重新加载后核对。".into()); }
        let mut next = settings.clone();
        import(&mut next, pending, false)?;
        Ok(next)
    }).map(|_| ())
}

pub fn matches_legacy(current: &AiSettings, legacy: &AiSettings) -> Result<bool, String> {
    let mut expected = legacy.clone();
    for model in &mut expected.models {
        let key = model.api_key.take().unwrap_or_default();
        if key.is_empty() { continue; }
        let Some(reference) = current.models.iter().find(|m| m.id == model.id).and_then(|m| m.api_key.as_deref()) else { return Ok(false) };
        if vault::get(reference)? != vault::decode_legacy(&key)? { return Ok(false); }
        model.api_key = Some(reference.into());
    }
    Ok(current == &expected)
}

pub fn change_model_secret(db: &AppDatabase, id: &str, provider: &AiProviderType, base_url: &str, secret: Option<&str>) -> Result<(), String> {
    transaction(db, |current, pending| {
        let mut next = current.ok_or(STALE)?.clone();
        let model = next.models.iter_mut().find(|m| m.id == id && &m.provider == provider && m.base_url == base_url).ok_or(STALE)?;
        if model.api_key.as_deref().is_some_and(|key| !vault::is_reference(key)) { return Err(STALE.into()); }
        model.api_key = secret.map(|value| pending.create(value)).transpose()?;
        Ok(next)
    }).map(|_| ())
}
