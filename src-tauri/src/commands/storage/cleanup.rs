use super::{StorageCleanupResult, StorageSettings};
use crate::storage::AppDatabase;
use ring::{
    digest::{Context, SHA256},
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{types::ValueRef, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

const STALE: &str = "CLEANUP_CHANGED: 清理范围已变化或预览已过期，请重新预览。";

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Expired,
    Accounts,
    Reviews,
    Skills,
    LegacyModels,
}

pub struct Paths {
    pub cache: PathBuf,
    pub logs: PathBuf,
    pub legacy: PathBuf,
}

impl Paths {
    pub fn from_app(app: &tauri::AppHandle) -> Result<Self, String> {
        let resolver = app.path();
        Ok(Self {
            cache: resolver
                .app_cache_dir()
                .map_err(|e| e.to_string())?
                .join("lumina"),
            logs: resolver.app_log_dir().map_err(|e| e.to_string())?,
            legacy: resolver
                .app_config_dir()
                .map_err(|e| e.to_string())?
                .join("ai-settings.json"),
        })
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct File {
    category: &'static str,
    path: PathBuf,
    modified: SystemTime,
    size: u64,
    checksum: Option<Vec<u8>>,
}

fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn inspect_file(path: &Path, category: &'static str, cutoff: u64) -> Result<Option<File>, String> {
    let meta = fs::symlink_metadata(path).map_err(|_| STALE)?;
    if !meta.is_file() || link(&meta) {
        return Ok(None);
    }
    let modified = meta.modified().map_err(|_| STALE)?;
    let legacy = category == "legacyFiles";
    if !legacy
        && modified
            .duration_since(UNIX_EPOCH)
            .map_err(|_| STALE)?
            .as_millis()
            >= cutoff as u128
    {
        return Ok(None);
    }
    let checksum = if legacy {
        let bytes = fs::read(path).map_err(|_| "无法核验旧模型配置，已暂停清理。")?;
        Some(ring::digest::digest(&SHA256, &bytes).as_ref().to_vec())
    } else {
        None
    };
    Ok(Some(File {
        category,
        path: path.to_owned(),
        modified,
        size: meta.len(),
        checksum,
    }))
}

fn collect(
    root: &Path,
    category: &'static str,
    cutoff: u64,
    files: &mut Vec<File>,
) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(STALE.into()),
    };
    if link(&metadata) {
        return Ok(());
    }
    if metadata.is_dir() && category != "legacyFiles" {
        for item in fs::read_dir(root).map_err(|_| STALE)? {
            collect(&item.map_err(|_| STALE)?.path(), category, cutoff, files)?;
        }
    } else if let Some(file) = inspect_file(root, category, cutoff)? {
        files.push(file);
    }
    Ok(())
}

// Queries and predicates are compiled into the app. No path, table, or
// retention cutoff from a renderer can select additional records.
fn queries(scope: Scope, now: u64, cutoff: u64) -> Vec<(&'static str, &'static str, String)> {
    match scope {
        Scope::Expired => vec![
            (
                "git",
                "git_commit_history",
                format!("expires_at < {now} OR created_at < {cutoff}"),
            ),
            (
                "devdock",
                "devdock_run_history",
                format!("expires_at < {now} OR started_at < {cutoff}"),
            ),
            (
                "reviews",
                "review_sessions",
                format!("is_pinned=0 AND expires_at < {now}"),
            ),
        ],
        Scope::Accounts => vec![("accounts", "app_quota_accounts", "1".into())],
        Scope::Skills => vec![("skills", "skill_install_history", "1".into())],
        Scope::Reviews => vec![("reviews", "review_sessions", "1".into())],
        Scope::LegacyModels => Vec::new(),
    }
}

fn fingerprint(
    conn: &Connection,
    table: &str,
    predicate: &str,
    digest: &mut Context,
) -> Result<u64, String> {
    let query = format!("SELECT * FROM {table} WHERE {predicate} ORDER BY rowid");
    let mut statement = conn.prepare(&query).map_err(|e| e.to_string())?;
    let columns = statement.column_count();
    let mut rows = statement.query([]).map_err(|e| e.to_string())?;
    let mut count = 0;
    digest.update(table.as_bytes());
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        for i in 0..columns {
            let value = row.get_ref(i).map_err(|e| e.to_string())?;
            match value {
                ValueRef::Null => digest.update(&[0]),
                ValueRef::Integer(n) => {
                    digest.update(&[1]);
                    digest.update(&n.to_le_bytes());
                }
                ValueRef::Real(n) => {
                    digest.update(&[2]);
                    digest.update(&n.to_le_bytes());
                }
                ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
                    digest.update(&[if matches!(value, ValueRef::Text(_)) {
                        3
                    } else {
                        4
                    }]);
                    digest.update(&bytes.len().to_le_bytes());
                    digest.update(bytes);
                }
            }
        }
        count += 1;
    }
    Ok(count)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub scope: Scope,
    pub counts: BTreeMap<&'static str, u64>,
    pub token: String,
    cutoff: u64,
    #[serde(skip)]
    now: u64,
    #[serde(skip)]
    days: u32,
    #[serde(skip)]
    files: Vec<File>,
    #[serde(skip)]
    digest: Vec<u8>,
}

impl Plan {
    pub fn preview(
        db: &AppDatabase,
        paths: &Paths,
        scope: Scope,
        now: u64,
        days: u32,
    ) -> Result<Self, String> {
        let mut connection = db.connect_read()?;
        let tx = connection.transaction().map_err(|e| e.to_string())?;
        let mut plan = Self::inspect(&tx, paths, scope, now, days)?;
        let mut bytes = [0u8; 16];
        SystemRandom::new().fill(&mut bytes).map_err(|_| STALE)?;
        plan.token = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Ok(plan)
    }

    fn inspect(
        conn: &Connection,
        paths: &Paths,
        scope: Scope,
        now: u64,
        days: u32,
    ) -> Result<Self, String> {
        let cutoff = now.saturating_sub(u64::from(days) * 86_400_000);
        let mut digest = Context::new(&SHA256);
        let mut counts = BTreeMap::new();
        for (category, table, condition) in queries(scope, now, cutoff) {
            counts.insert(category, fingerprint(conn, table, &condition, &mut digest)?);
            if table == "review_sessions" {
                let condition =
                    format!("session_id IN (SELECT id FROM review_sessions WHERE {condition})");
                for child in ["review_files", "review_findings", "review_ai_calls"] {
                    fingerprint(conn, child, &condition, &mut digest)?;
                }
            }
        }
        let mut files = Vec::new();
        match scope {
            Scope::Expired => {
                collect(&paths.cache, "cache", cutoff, &mut files)?;
                collect(&paths.logs, "logs", cutoff, &mut files)?;
            }
            Scope::LegacyModels => collect(&paths.legacy, "legacyFiles", cutoff, &mut files)?,
            _ => (),
        }
        files.sort();
        for file in &files {
            *counts.entry(file.category).or_default() += 1;
        }
        Ok(Self {
            scope,
            counts,
            token: String::new(),
            cutoff,
            now,
            days,
            files,
            digest: digest.finish().as_ref().to_owned(),
        })
    }

    pub fn apply(self, db: &AppDatabase, paths: &Paths) -> Result<StorageCleanupResult, String> {
        let mut conn = db.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let current = Self::inspect(&tx, paths, self.scope, self.now, self.days)?;
        if self.digest != current.digest
            || self.files != current.files
            || self.counts != current.counts
        {
            return Err(STALE.into());
        }
        let mut deleted_records = 0;
        for (category, table, condition) in queries(self.scope, self.now, self.cutoff) {
            let count = tx
                .execute(&format!("DELETE FROM {table} WHERE {condition}"), [])
                .map_err(|e| e.to_string())? as u64;
            if count != self.counts[category] {
                return Err(STALE.into());
            }
            deleted_records += count;
        }
        tx.commit().map_err(|e| e.to_string())?;
        let (mut deleted_files, mut reclaimed_bytes) = (0, 0);
        let mut failures = Vec::new();
        for file in self.files {
            let root = match file.category {
                "cache" => &paths.cache,
                "logs" => &paths.logs,
                _ => &paths.legacy,
            };
            let safe = file
                .path
                .ancestors()
                .take_while(|p| Some(*p) != root.parent())
                .all(|p| fs::symlink_metadata(p).is_ok_and(|m| !link(&m)));
            if safe
                && inspect_file(&file.path, file.category, self.cutoff)
                    .ok()
                    .flatten()
                    .as_ref()
                    == Some(&file)
                && fs::remove_file(&file.path).is_ok()
            {
                deleted_files += 1;
                reclaimed_bytes += file.size;
            } else if !failures.contains(&file.category) {
                failures.push(file.category);
            }
        }
        Ok(StorageCleanupResult {
            performed: true,
            deleted_records,
            deleted_files,
            reclaimed_bytes,
            failures,
            completed_at: None,
            cutoff: Some(self.cutoff),
        })
    }
}

#[derive(Default)]
pub struct Pending(pub Mutex<Option<Plan>>);

impl Pending {
    pub fn take(
        &self,
        token: Option<&str>,
        now: u64,
        settings: &StorageSettings,
    ) -> Result<Plan, String> {
        let mut state = self.0.lock().map_err(|_| STALE)?;
        let plan = state.as_ref().ok_or(STALE)?;
        if token != Some(plan.token.as_str())
            || plan.days != settings.retention_days
            || now < plan.now
            || now - plan.now > 300_000
        {
            return Err(STALE.into());
        }
        state.take().ok_or_else(|| STALE.into())
    }
}
