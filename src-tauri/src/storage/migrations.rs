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
    r#"
    CREATE TABLE IF NOT EXISTS skill_registry_snapshot (
      id INTEGER PRIMARY KEY CHECK (id = 1),
      version TEXT NOT NULL,
      updated_at INTEGER NOT NULL,
      description TEXT,
      pipelines_json TEXT NOT NULL DEFAULT '[]'
    );
    CREATE TABLE IF NOT EXISTS skill_registry_entries (
      id TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      description TEXT NOT NULL,
      stage TEXT NOT NULL,
      payload_json TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_skill_registry_stage_name
      ON skill_registry_entries(stage, name);
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS skill_install_history (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      skill_id TEXT NOT NULL,
      display_name TEXT NOT NULL,
      sub_skill_id TEXT,
      git_url TEXT NOT NULL,
      sub_path TEXT,
      target_mode TEXT NOT NULL,
      target_agents_json TEXT NOT NULL DEFAULT '[]',
      project_cwd TEXT,
      status TEXT NOT NULL,
      message TEXT NOT NULL,
      installed_paths_json TEXT NOT NULL DEFAULT '[]',
      created_at INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_skill_install_history_created
      ON skill_install_history(created_at DESC, id DESC);
    "#,
    r#"
    UPDATE skill_install_history
      SET display_name = COALESCE(NULLIF(sub_skill_id, ''), skill_id)
      WHERE display_name = '';
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_skill_registry_category
      ON skill_registry_entries(category, stage);

    CREATE VIRTUAL TABLE IF NOT EXISTS skill_registry_fts USING fts5(
      id UNINDEXED,
      name_tokens,
      title_tokens,
      task_tokens,
      guide_tokens,
      desc_tokens,
      tokenize = 'unicode61 remove_diacritics 2'
    );

    CREATE VIRTUAL TABLE IF NOT EXISTS skill_registry_fts_vocab
      USING fts5vocab(skill_registry_fts, 'row');
    "#,
    r#"
    -- Migration 11: Add operationId, itemKey, targetOutcomesJson, retryOfOperationId to skill_install_history
    SELECT 1;
    "#,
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
    if version == 9 {
        let table_exists: bool = transaction
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'skill_install_history'",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if table_exists {
            let mut statement = transaction
                .prepare("PRAGMA table_info(skill_install_history)")
                .map_err(|error| format!("检查技能安装记录字段失败: {error}"))?;
            let columns = statement
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|error| format!("读取技能安装记录字段失败: {error}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("读取技能安装记录字段失败: {error}"))?;
            if !columns.iter().any(|column| column == "display_name") {
                transaction
                    .execute_batch("ALTER TABLE skill_install_history ADD COLUMN display_name TEXT NOT NULL DEFAULT '';")
                    .map_err(|error| format!("补齐技能安装记录名称字段失败: {error}"))?;
            }
        }
    }
    if version == 10 {
        let mut statement = transaction
            .prepare("PRAGMA table_info(skill_registry_entries)")
            .map_err(|error| format!("检查技能目录表结构失败: {error}"))?;
        let columns = statement
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|error| format!("读取技能目录表字段失败: {error}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("解析技能目录表字段失败: {error}"))?;

        let required_columns: &[(&str, &str)] = &[
            ("title_zh", "TEXT NOT NULL DEFAULT ''"),
            ("category", "TEXT NOT NULL DEFAULT 'general'"),
            ("tags_text", "TEXT NOT NULL DEFAULT ''"),
            ("guide_text", "TEXT NOT NULL DEFAULT ''"),
            ("repo_key", "TEXT NOT NULL DEFAULT ''"),
            ("repo_stars", "INTEGER NOT NULL DEFAULT 0"),
            ("spec_score", "INTEGER NOT NULL DEFAULT 0"),
        ];
        for (col_name, col_def) in required_columns {
            if !columns.iter().any(|c| c == col_name) {
                let alter_sql = format!(
                    "ALTER TABLE skill_registry_entries ADD COLUMN {col_name} {col_def};"
                );
                transaction
                    .execute_batch(&alter_sql)
                    .map_err(|error| format!("补齐技能目录字段 {col_name} 失败: {error}"))?;
            }
        }
    }
    if version == 11 {
        let table_exists: bool = transaction
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'skill_install_history'",
                [],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if table_exists {
            let mut statement = transaction
                .prepare("PRAGMA table_info(skill_install_history)")
                .map_err(|error| format!("检查技能安装记录表结构失败: {error}"))?;
            let columns = statement
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|error| format!("读取技能安装记录字段失败: {error}"))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("解析技能安装记录字段失败: {error}"))?;

            let history_columns: &[(&str, &str)] = &[
                ("operation_id", "TEXT"),
                ("item_key", "TEXT"),
                ("target_outcomes_json", "TEXT NOT NULL DEFAULT '[]'"),
                ("retry_of_operation_id", "TEXT"),
            ];
            for (col_name, col_def) in history_columns {
                if !columns.iter().any(|c| c == col_name) {
                    let alter_sql = format!(
                        "ALTER TABLE skill_install_history ADD COLUMN {col_name} {col_def};"
                    );
                    transaction
                        .execute_batch(&alter_sql)
                        .map_err(|error| format!("补齐技能安装记录字段 {col_name} 失败: {error}"))?;
                }
            }
        }
    }
    // Some legacy installations contain only the skill catalog.
    let sql = if version == 12 && !transaction.table_exists(None, "devdock_run_history")
        .map_err(|error| format!("检查运行历史表失败: {error}"))? { "" } else { sql };
    transaction
        .execute_batch(sql)
        .map_err(|error| format!("执行 SQLite migration v{version} 失败: {error}"))?;
    if version == 10 {
        crate::storage::skill_registry_repository::backfill_skill_registry_fts_tx(transaction)?;
    }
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
        // Migration 9 can run, but v10 requires a pre-existing registry.
        connection.execute_batch("CREATE TABLE keep(id INTEGER); INSERT INTO keep VALUES (42);
            CREATE TABLE skill_install_history(skill_id TEXT, sub_skill_id TEXT);
            INSERT INTO skill_install_history VALUES ('fixture', null);
            PRAGMA user_version=8;").unwrap();
        assert!(run_migrations(&mut connection).is_err());
        drop(connection);
        let mut connection = Connection::open(&path).unwrap();
        assert_eq!(connection.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 8);
        assert_eq!(connection.query_row("SELECT count(*) FROM pragma_table_info('skill_install_history') WHERE name='display_name'",
            [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(connection.query_row("SELECT id FROM keep", [], |r| r.get::<_, i64>(0)).unwrap(), 42);
        assert_eq!(backups(dir.path()).len(), 1);
        assert!(run_migrations(&mut connection).is_err());
        assert_eq!(connection.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 8);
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

        let display_name_exists = connection
            .prepare("PRAGMA table_info(skill_install_history)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .any(|column| column.unwrap() == "display_name");
        assert!(display_name_exists);

        let fts_exists: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('skill_registry_fts', 'skill_registry_fts_vocab')",
                [],
                |row| row.get(0),
            )
            .expect("fts table count");
        assert_eq!(fts_exists, 2);
    }

    #[test]
    fn migration_repairs_existing_install_history_without_losing_rows() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(r#"
            CREATE TABLE skill_registry_snapshot (
              id INTEGER PRIMARY KEY CHECK (id = 1),
              version TEXT NOT NULL,
              updated_at INTEGER NOT NULL,
              description TEXT,
              pipelines_json TEXT NOT NULL DEFAULT '[]'
            );
            CREATE TABLE skill_registry_entries (
              id TEXT PRIMARY KEY,
              name TEXT NOT NULL,
              description TEXT NOT NULL,
              stage TEXT NOT NULL,
              payload_json TEXT NOT NULL
            );
            CREATE TABLE skill_install_history (
              id INTEGER PRIMARY KEY AUTOINCREMENT,
              skill_id TEXT NOT NULL,
              sub_skill_id TEXT,
              git_url TEXT NOT NULL,
              sub_path TEXT,
              target_mode TEXT NOT NULL,
              target_agents_json TEXT NOT NULL DEFAULT '[]',
              project_cwd TEXT,
              status TEXT NOT NULL,
              message TEXT NOT NULL,
              installed_paths_json TEXT NOT NULL DEFAULT '[]',
              created_at INTEGER NOT NULL
            );
            INSERT INTO skill_install_history (skill_id, sub_skill_id, git_url, target_mode, status, message, created_at)
              VALUES ('catalog-native', 'native-ui', 'https://example.com/native', 'specific_agent', 'success', '已安装', 123);
            PRAGMA user_version = 8;
        "#).unwrap();

        run_migrations(&mut connection).unwrap();
        let (name, source): (String, String) = connection.query_row(
            "SELECT display_name, git_url FROM skill_install_history WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).unwrap();
        assert_eq!(name, "native-ui");
        assert_eq!(source, "https://example.com/native");
        run_migrations(&mut connection).unwrap();
        assert_eq!(connection.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), MIGRATIONS.len() as i64);
    }

    #[test]
    fn migration_v10_upgrades_legacy_v9_skill_registry_and_backfills_fts5() {
        let mut connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(r#"
            CREATE TABLE skill_registry_snapshot (
              id INTEGER PRIMARY KEY CHECK (id = 1),
              version TEXT NOT NULL,
              updated_at INTEGER NOT NULL,
              description TEXT,
              pipelines_json TEXT NOT NULL DEFAULT '[]'
            );
            CREATE TABLE skill_registry_entries (
              id TEXT PRIMARY KEY,
              name TEXT NOT NULL,
              description TEXT NOT NULL,
              stage TEXT NOT NULL,
              payload_json TEXT NOT NULL
            );
            INSERT INTO skill_registry_entries (id, name, description, stage, payload_json)
              VALUES (
                'legacy-i18n-1',
                'vue-i18n-translator',
                'Translate Vue3 and Angular locale files',
                'coding',
                '{"id":"legacy-i18n-1","name":"vue-i18n-translator","titleZh":"Vue3 与 Angular 国际化配置助手","description":"Translate Vue3 and Angular locale files","stage":"coding","category":"frontend","tags":["i18n","locale"],"source":{"repoKey":"acme/vue-i18n-translator"},"metrics":{"github":{"stars":42},"quality":{"specCompleteness":90}}}'
              );
            PRAGMA user_version = 9;
        "#).unwrap();

        run_migrations(&mut connection).unwrap();

        let version: i64 = connection.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);

        let (title_zh, category, repo_stars, spec_score): (String, String, i64, i64) = connection
            .query_row(
                "SELECT title_zh, category, repo_stars, spec_score FROM skill_registry_entries WHERE id = 'legacy-i18n-1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(title_zh, "Vue3 与 Angular 国际化配置助手");
        assert_eq!(category, "frontend");
        assert_eq!(repo_stars, 42);
        assert_eq!(spec_score, 90);

        let fts_match_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM skill_registry_fts WHERE skill_registry_fts MATCH '\"angular\" AND \"国际 际化\"'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(fts_match_count, 1, "Legacy v9 entries must be searchable in FTS5 immediately after v10 migration");
    }
}
