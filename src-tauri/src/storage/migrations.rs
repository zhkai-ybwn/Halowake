use rusqlite::{Connection, Transaction};

const MIGRATIONS: &[&str] = &[
    r#"
    CREATE TABLE IF NOT EXISTS review_sessions (
      id TEXT PRIMARY KEY,
      repo_root TEXT NOT NULL,
      diff_fingerprint TEXT NOT NULL,
      status TEXT NOT NULL,
      phase TEXT NOT NULL,
      progress_done INTEGER NOT NULL DEFAULT 0,
      progress_total INTEGER NOT NULL DEFAULT 0,
      current_file TEXT,
      budget_mode TEXT NOT NULL,
      model_id TEXT NOT NULL,
      rule_snapshot_json TEXT NOT NULL DEFAULT '[]',
      selected_files_json TEXT NOT NULL,
      overview_json TEXT NOT NULL DEFAULT '{}',
      limitations_json TEXT NOT NULL DEFAULT '[]',
      input_tokens INTEGER NOT NULL DEFAULT 0,
      output_tokens INTEGER NOT NULL DEFAULT 0,
      usage_estimated INTEGER NOT NULL DEFAULT 1,
      error_message TEXT,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL,
      completed_at INTEGER,
      expires_at INTEGER,
      is_pinned INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE IF NOT EXISTS review_files (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      session_id TEXT NOT NULL REFERENCES review_sessions(id) ON DELETE CASCADE,
      path TEXT NOT NULL,
      change_kind TEXT NOT NULL DEFAULT 'modified',
      attention_score INTEGER NOT NULL DEFAULT 0,
      score_categories_json TEXT NOT NULL DEFAULT '[]',
      score_breakdown_json TEXT NOT NULL DEFAULT '[]',
      selected INTEGER NOT NULL DEFAULT 1,
      review_status TEXT NOT NULL DEFAULT 'pending',
      batch_id TEXT,
      limitation TEXT,
      UNIQUE(session_id, path)
    );

    CREATE TABLE IF NOT EXISTS review_findings (
      id TEXT PRIMARY KEY,
      session_id TEXT NOT NULL REFERENCES review_sessions(id) ON DELETE CASCADE,
      file_path TEXT NOT NULL,
      fingerprint TEXT NOT NULL,
      source TEXT NOT NULL,
      rule_id TEXT,
      category TEXT NOT NULL,
      severity TEXT NOT NULL,
      confidence REAL NOT NULL,
      start_line INTEGER NOT NULL,
      end_line INTEGER NOT NULL,
      title TEXT NOT NULL,
      problem TEXT NOT NULL,
      impact TEXT NOT NULL,
      trigger_scenario TEXT NOT NULL,
      evidence TEXT NOT NULL,
      suggestion TEXT,
      verified INTEGER NOT NULL DEFAULT 0,
      status TEXT NOT NULL DEFAULT 'open',
      user_note TEXT,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL,
      UNIQUE(session_id, fingerprint)
    );

    CREATE TABLE IF NOT EXISTS review_rules (
      id TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      description TEXT,
      kind TEXT NOT NULL,
      enabled INTEGER NOT NULL DEFAULT 1,
      severity TEXT NOT NULL,
      category TEXT NOT NULL,
      include_globs_json TEXT NOT NULL DEFAULT '[]',
      exclude_globs_json TEXT NOT NULL DEFAULT '[]',
      languages_json TEXT NOT NULL DEFAULT '[]',
      definition_json TEXT NOT NULL,
      version INTEGER NOT NULL DEFAULT 1,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );

    CREATE TABLE IF NOT EXISTS review_ai_calls (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      session_id TEXT NOT NULL REFERENCES review_sessions(id) ON DELETE CASCADE,
      batch_id TEXT NOT NULL,
      model_id TEXT NOT NULL,
      files_json TEXT NOT NULL,
      input_tokens INTEGER NOT NULL DEFAULT 0,
      output_tokens INTEGER NOT NULL DEFAULT 0,
      usage_estimated INTEGER NOT NULL DEFAULT 1,
      duration_ms INTEGER NOT NULL DEFAULT 0,
      status TEXT NOT NULL,
      error_message TEXT,
      created_at INTEGER NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_review_sessions_repo_created
      ON review_sessions(repo_root, created_at DESC);
    CREATE INDEX IF NOT EXISTS idx_review_sessions_status_updated
      ON review_sessions(status, updated_at DESC);
    CREATE INDEX IF NOT EXISTS idx_review_sessions_expiry
      ON review_sessions(expires_at, is_pinned);
    CREATE INDEX IF NOT EXISTS idx_review_findings_session_severity
      ON review_findings(session_id, severity, confidence DESC);
    CREATE INDEX IF NOT EXISTS idx_review_findings_session_status
      ON review_findings(session_id, status);
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS git_commit_history (
      id TEXT PRIMARY KEY,
      repo_path TEXT NOT NULL,
      repo_name TEXT NOT NULL,
      title TEXT NOT NULL,
      body TEXT NOT NULL DEFAULT '',
      source TEXT NOT NULL DEFAULT 'ai',
      selected_file_count INTEGER NOT NULL DEFAULT 0,
      created_at INTEGER NOT NULL,
      expires_at INTEGER
    );

    CREATE TABLE IF NOT EXISTS devdock_projects (
      path TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      is_pinned INTEGER NOT NULL DEFAULT 0,
      sort_order INTEGER NOT NULL DEFAULT 0,
      created_at INTEGER NOT NULL,
      opened_at INTEGER NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_git_commit_history_repo
      ON git_commit_history(repo_path, created_at DESC);
    CREATE INDEX IF NOT EXISTS idx_git_commit_history_expiry
      ON git_commit_history(expires_at);
    CREATE INDEX IF NOT EXISTS idx_devdock_projects_opened
      ON devdock_projects(opened_at DESC);
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS devdock_run_history (
      id TEXT PRIMARY KEY,
      project_path TEXT NOT NULL,
      project_name TEXT NOT NULL,
      command_id TEXT NOT NULL,
      command_name TEXT NOT NULL,
      executor TEXT NOT NULL DEFAULT '',
      command_preview TEXT,
      exit_code INTEGER,
      status TEXT NOT NULL,
      started_at INTEGER NOT NULL,
      duration_ms INTEGER NOT NULL DEFAULT 0,
      last_log_line TEXT,
      expires_at INTEGER
    );

    CREATE INDEX IF NOT EXISTS idx_devdock_run_history_proj_started
      ON devdock_run_history(project_path, started_at DESC);
    CREATE INDEX IF NOT EXISTS idx_devdock_run_history_started
      ON devdock_run_history(started_at DESC);
    CREATE INDEX IF NOT EXISTS idx_devdock_run_history_expiry
      ON devdock_run_history(expires_at);
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS app_ai_settings (
      key TEXT PRIMARY KEY,
      settings_json TEXT NOT NULL,
      updated_at INTEGER NOT NULL
    );

    CREATE TABLE IF NOT EXISTS app_quota_accounts (
      id TEXT PRIMARY KEY,
      account_json TEXT NOT NULL,
      enabled INTEGER NOT NULL DEFAULT 1,
      sort_order INTEGER NOT NULL DEFAULT 0,
      updated_at INTEGER NOT NULL
    );
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS codex_report_templates (
      id TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      content TEXT NOT NULL,
      is_builtin INTEGER NOT NULL DEFAULT 0,
      sort_order INTEGER NOT NULL DEFAULT 0,
      created_at INTEGER NOT NULL,
      updated_at INTEGER NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_codex_report_templates_sort
      ON codex_report_templates(sort_order ASC, updated_at DESC);
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS app_metadata (
      key TEXT PRIMARY KEY,
      value TEXT NOT NULL,
      updated_at INTEGER NOT NULL
    );
    "#,
    // Versions 7–11 belonged to the retired catalog and installer. Keep their
    // positions so upgrades reach v12 without creating or rewriting legacy data.
    "", // 7
    "", // 8
    "", // 9
    "", // 10
    "", // 11
    r#"
    -- Existing rows have no approved execution revision.
    ALTER TABLE devdock_run_history ADD COLUMN config_revision TEXT;
    ALTER TABLE devdock_run_history ADD COLUMN working_directory TEXT;
    "#,
];

pub(super) fn supported_version(connection: &Connection) -> Result<usize, String> {
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| format!("读取 SQLite schema 版本失败: {error}"))?;
    let latest = MIGRATIONS.len();
    if version < 0 || version > latest as i64 {
        return Err(format!(
            "DB_VERSION_UNSUPPORTED: 数据库版本 {version} 不在本应用支持的范围 0–{latest} 内。\
             已停止启动，请使用与该数据库兼容的版本。"
        ));
    }
    Ok(version as usize)
}

fn backup_before_upgrade(
    transaction: &Transaction<'_>,
    version: usize,
) -> Result<Option<std::path::PathBuf>, String> {
    use rusqlite::{backup::NO_PROGRESS, OpenFlags, MAIN_DB};
    use std::path::Path;

    let path = transaction.path().ok_or("无法确定 SQLite 数据库路径。")?;
    if path.is_empty() {
        return Ok(None); // In-memory database.
    }
    let populated: bool = transaction
        .query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema)", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if !populated && version == 0 {
        return Ok(None);
    }

    // The immediate transaction excludes other writers. A separate reader sees
    // the committed pages, including those that have not left the WAL yet.
    let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let dir = Path::new(path).parent().ok_or("无法确定 SQLite 数据库目录。")?;
    let tmp = tempfile::Builder::new()
        .prefix(&format!("lumina-before-v{version}-"))
        .suffix(".tmp")
        .tempfile_in(dir)
        .map_err(|e| e.to_string())?;
    source.backup(MAIN_DB, tmp.path(), NO_PROGRESS).map_err(|e| e.to_string())?;
    {
        let copy = Connection::open(tmp.path()).map_err(|e| e.to_string())?;
        copy.execute_batch("PRAGMA journal_mode = DELETE;").map_err(|e| e.to_string())?;
        let integrity: String = copy.query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if integrity != "ok" || supported_version(&copy)? != version {
            return Err("备份校验未通过，已取消迁移。".into());
        }
    }
    tmp.as_file().sync_all().map_err(|e| e.to_string())?;
    let backup = tmp.path().with_extension("backup");
    tmp.persist_noclobber(&backup).map_err(|e| e.to_string())?;
    Ok(Some(backup))
}

pub fn run_migrations(connection: &mut Connection) -> Result<(), String> {
    if supported_version(connection)? == MIGRATIONS.len() {
        return Ok(());
    }
    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|error| format!("开启 SQLite migration 事务失败: {error}"))?;
    let current = supported_version(&transaction)?;
    if current == MIGRATIONS.len() {
        return Ok(());
    }
    let backup = backup_before_upgrade(&transaction, current)
        .map_err(|error| format!("DB_BACKUP_FAILED: 无法生成并校验迁移前备份，未开始迁移。{error}"))?;
    let recovery = backup.as_ref().map(|path| format!("迁移前备份位于 {}。", path.display())).unwrap_or_default();
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        apply_migration(&transaction, index + 1, sql)
            .map_err(|e| format!("DB_MIGRATION_FAILED: {e}。{recovery}"))?;
    }
    transaction.commit().map_err(|e| format!("DB_MIGRATION_FAILED: 提交 SQLite 迁移失败。{e}。{recovery}"))
}

fn apply_migration(transaction: &Transaction<'_>, version: usize, sql: &str) -> Result<(), String> {
    // Some older databases have no DevDock history table.
    let sql = if version == 12
        && !transaction
            .table_exists(None, "devdock_run_history")
            .map_err(|error| format!("检查运行历史表失败: {error}"))?
    {
        ""
    } else {
        sql
    };
    transaction
        .execute_batch(sql)
        .map_err(|error| format!("执行 SQLite migration v{version} 失败: {error}"))?;
    transaction
        .pragma_update(None, "user_version", i32::try_from(version).map_err(|_| "SQLite 版本超出范围")?)
        .map_err(|error| format!("更新 SQLite schema 版本失败: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backups(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        std::fs::read_dir(dir).unwrap().flatten().map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "backup"))
            .collect()
    }

    #[test]
    fn rerun_revision_migration_preserves_legacy_history_without_implied_approval() {
        let mut connection = Connection::open_in_memory().unwrap();
        let tx = connection.transaction().unwrap();
        for (index, sql) in MIGRATIONS.iter().take(11).enumerate() {
            apply_migration(&tx, index + 1, sql).unwrap();
        }
        tx.execute("INSERT INTO devdock_run_history (id,project_path,project_name,command_id,command_name,status,started_at,duration_ms)
            VALUES ('old','a','a','package:dev','dev','done',5,1)", []).unwrap();
        apply_migration(&tx, 12, MIGRATIONS[11]).unwrap();
        let legacy: (String, Option<String>, Option<String>) = tx.query_row(
            "SELECT id,config_revision,working_directory FROM devdock_run_history", [],
            |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).unwrap();
        assert_eq!(legacy, ("old".into(),None,None));
    }

    #[test]
    fn future_version_fails_before_journal_changes_or_business_connections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.db");
        let mut connection = Connection::open(&path).unwrap();
        connection.execute_batch("CREATE TABLE future (content TEXT); INSERT INTO future VALUES ('keep'); PRAGMA user_version=999;").unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let error = run_migrations(&mut connection).unwrap_err();
        assert!(error.contains("999") && error.contains(&MIGRATIONS.len().to_string()));
        drop(connection);
        let db = crate::storage::AppDatabase::from_path(path.clone());
        assert!(db.connect().unwrap_err().contains("999"));
        assert!(db.connect_read().unwrap_err().contains("999"));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn upgrade_preserves_a_reopenable_wal_snapshot_and_skips_current_and_empty_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.db");
        let mut connection = Connection::open(&path).unwrap();
        connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;").unwrap();
        run_migrations(&mut connection).unwrap();
        assert!(backups(dir.path()).is_empty());
        drop(connection);
        let path = dir.path().join("older.db");
        let mut connection = Connection::open(&path).unwrap();
        connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;").unwrap();
        let tx = connection.transaction().unwrap();
        for (index, sql) in MIGRATIONS.iter().take(8).enumerate() {
            apply_migration(&tx, index + 1, sql).unwrap();
        }
        tx.commit().unwrap();
        connection.execute_batch("CREATE TABLE fixture(id INTEGER PRIMARY KEY, text TEXT);
            INSERT INTO fixture VALUES(42, 'original'), (99, 'wal');").unwrap();
        let schema = |c: &Connection| c.query_row(
            "SELECT group_concat(sql, ';') FROM (SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name)",
            [], |row| row.get::<_, String>(0),
        ).unwrap();
        let before = schema(&connection);
        run_migrations(&mut connection).unwrap();
        run_migrations(&mut connection).unwrap();
        assert_eq!(connection.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), MIGRATIONS.len() as i64);
        connection.execute_batch("UPDATE fixture SET text = 'after';").unwrap();
        let snapshots = backups(dir.path());
        assert_eq!(snapshots.len(), 1);
        let restored = dir.path().join("restore.db");
        std::fs::copy(&snapshots[0], &restored).unwrap();
        let mut old = Connection::open(&restored).unwrap();
        assert_eq!(schema(&old), before);
        assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 8);
        assert_eq!(old.query_row("SELECT count(*) FROM fixture", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
        assert_eq!(old.query_row("SELECT text FROM fixture WHERE id=99", [], |r| r.get::<_, String>(0)).unwrap(), "wal");
        run_migrations(&mut old).unwrap();
        assert_eq!(schema(&old), schema(&connection));
    }

    #[test]
    fn later_migration_failure_rolls_back_the_entire_upgrade_and_can_retry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("partial.db");
        let mut connection = Connection::open(&path).unwrap();
        // The second v12 ALTER conflicts after v6 and the first ALTER have run.
        connection
            .execute_batch(
                "CREATE TABLE devdock_run_history (id INTEGER, working_directory TEXT);
                 INSERT INTO devdock_run_history VALUES (42, 'keep');
                 PRAGMA user_version=5;",
            )
            .unwrap();
        assert!(run_migrations(&mut connection).unwrap_err().contains("v12"));
        drop(connection);
        let mut connection = Connection::open(&path).unwrap();
        assert_eq!(supported_version(&connection).unwrap(), 5);
        assert!(!connection.table_exists(None, "app_metadata").unwrap());
        assert!(connection
            .prepare("SELECT config_revision FROM devdock_run_history")
            .is_err());
        assert_eq!(backups(dir.path()).len(), 1);
        connection
            .execute_batch(
                "ALTER TABLE devdock_run_history RENAME COLUMN working_directory TO legacy_dir;",
            )
            .unwrap();
        run_migrations(&mut connection).unwrap();
        assert_eq!(supported_version(&connection).unwrap(), MIGRATIONS.len());
        let original: String = connection
            .query_row(
                "SELECT legacy_dir FROM devdock_run_history WHERE id = 42",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(original, "keep");
    }

    #[test]
    fn fresh_database_omits_retired_catalog_and_history() {
        let mut connection = Connection::open_in_memory().unwrap();
        run_migrations(&mut connection).unwrap();
        let count: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name GLOB 'skill_*'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn migration_creates_review_and_history_schema() {
        let mut connection = Connection::open_in_memory().expect("memory database");
        run_migrations(&mut connection).expect("migration");
        let review_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name LIKE 'review_%'",
                [],
                |row| row.get(0),
            )
            .expect("review table count");
        assert_eq!(review_count, 5);

        let history_exists: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('git_commit_history', 'devdock_projects', 'devdock_run_history', 'app_ai_settings', 'app_quota_accounts', 'codex_report_templates')",
                [],
                |row| row.get(0),
            )
            .expect("history table count");
        assert_eq!(history_exists, 6);

        let metadata_exists: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'app_metadata'",
                [],
                |row| row.get(0),
            )
            .expect("metadata table count");
        assert_eq!(metadata_exists, 1);
    }

    #[test]
    fn legacy_catalog_and_history_are_left_untouched_during_upgrade() {
        for version in 7..=11 {
            let mut connection = Connection::open_in_memory().unwrap();
            connection
                .execute_batch(
                    "CREATE TABLE devdock_run_history (id TEXT);
                     INSERT INTO devdock_run_history VALUES ('old');
                     CREATE TABLE skill_registry_entries (id TEXT, payload_json TEXT);
                     INSERT INTO skill_registry_entries VALUES ('legacy', 'unparsed');
                     CREATE TABLE skill_install_history (skill_id TEXT);
                     INSERT INTO skill_install_history VALUES ('keep');",
                )
                .unwrap();
            connection
                .pragma_update(None, "user_version", version)
                .unwrap();
            run_migrations(&mut connection).unwrap();
            run_migrations(&mut connection).unwrap();
            let intact: bool = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM skill_registry_entries
                                   WHERE id = 'legacy' AND payload_json = 'unparsed')
                        AND EXISTS(SELECT 1 FROM skill_install_history WHERE skill_id = 'keep')
                        AND EXISTS(SELECT 1 FROM devdock_run_history
                                   WHERE config_revision IS NULL AND working_directory IS NULL)",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(intact);
            assert!(!connection.table_exists(None, "skill_registry_fts").unwrap());
            assert_eq!(supported_version(&connection).unwrap(), MIGRATIONS.len());
        }
    }
}
