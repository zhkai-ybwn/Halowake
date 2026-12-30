#[cfg(test)]
use super::AppDatabase;

mod ai_settings_repository;
mod codex_report_template_repository;
mod devdock_repository;
mod git_history_repository;

pub use ai_settings_repository::{change_model_secret, matches_legacy, load_ai_settings_from_db, migrate_ai_settings_if_empty, save_ai_settings_to_db};
pub use codex_report_template_repository::{
    default_builtin_report_templates, delete_codex_report_template, list_codex_report_templates,
    reset_builtin_codex_report_templates, save_codex_report_template, CodexReportPromptTemplate,
    DEFAULT_STANDARD_REPORT_PROMPT, DEFAULT_STANDUP_PROMPT, DEFAULT_TECH_SUMMARY_PROMPT,
};

pub use devdock_repository::{
    clear_devdock_run_history_records, delete_expired_devdock_run_history, list_devdock_projects,
    list_devdock_run_history_records, remove_devdock_project_record, save_devdock_project_record,
    save_devdock_run_history_record, DevDockProjectRecord, DevDockRunHistoryRecord,
};
pub use git_history_repository::{
    clear_git_commit_history_entries, delete_expired_git_commit_history,
    list_git_commit_history_entries, save_git_commit_history_entry, GitCommitHistoryRecord,
};

// Old databases can contain native Windows separators, extra trailing slashes and
// different spellings of the same directory. Only the filesystem decides equivalence.
enum PathColumn { Projects, Runs, Commits }

impl PathColumn {
    fn stored(self, connection: &rusqlite::Connection, path: &str) -> Result<Vec<String>, String> {
        let canonical = crate::project_path::identity(path);
        let (table, column) = match self {
            Self::Projects => ("devdock_projects", "path"),
            Self::Runs => ("devdock_run_history", "project_path"),
            Self::Commits => ("git_commit_history", "repo_path"),
        };
        // Narrow candidates before filesystem access. A case-folded match alone is never enough.
        let sql = format!(r"SELECT DISTINCT {column} FROM {table}
            WHERE lower(rtrim(replace({column},'\','/'),'/')) = lower(rtrim(?1,'/'))");
        let mut statement = connection.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = statement.query_map([&canonical], |row| row.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut paths = Vec::new();
        for row in rows {
            let old = row.map_err(|e| e.to_string())?;
            if old == canonical || crate::project_path::identity(&old) == canonical {
                paths.push(old);
            }
        }
        if paths.is_empty() { paths.push(canonical); }
        Ok(paths)
    }

    fn json(self, connection: &rusqlite::Connection, path: &str) -> Result<String, String> {
        serde_json::to_string(&self.stored(connection, path)?).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::migrations::run_migrations;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn setup_test_db() -> AppDatabase {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_dir = std::env::temp_dir().join(format!("halowake-history-test-{}", nanos));
        let _ = std::fs::create_dir_all(&temp_dir);
        let db_path = temp_dir.join("test.db");
        let db = AppDatabase::from_path(db_path);
        let mut conn = db.connect().expect("connect");
        run_migrations(&mut conn).expect("migrations");
        db
    }

    #[test]
    fn saves_and_queries_commit_history_and_cleans_expired() {
        let db = setup_test_db();
        let entry = GitCommitHistoryRecord {
            id: "msg-1".to_string(),
            repo_path: "C:/test/repo".to_string(),
            repo_name: "repo".to_string(),
            title: "feat: initial commit".to_string(),
            body: "test description".to_string(),
            source: "ai".to_string(),
            selected_file_count: 2,
            created_at: 1000,
            expires_at: Some(2000),
        };
        save_git_commit_history_entry(&db, &entry).expect("save entry");

        db.connect().unwrap().execute(r"UPDATE git_commit_history SET repo_path='c:\test\repo\'", []).unwrap();
        let items = list_git_commit_history_entries(&db, Some("C:/test/repo"), 10).expect("list");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "feat: initial commit");

        let cleaned = delete_expired_git_commit_history(&db, 2500, 2500).expect("clean");
        assert_eq!(cleaned, 1);

        let items_after = list_git_commit_history_entries(&db, None, 10).expect("list after");
        assert_eq!(items_after.len(), 0);

        // 测试即使 expires_at 为 None，但 created_at 早于 cutoff 时也能被清理
        let entry_no_expiry = GitCommitHistoryRecord {
            id: "msg-2".to_string(),
            repo_path: "C:/test/repo".to_string(),
            repo_name: "repo".to_string(),
            title: "fix: test cutoff".to_string(),
            body: "description".to_string(),
            source: "manual".to_string(),
            selected_file_count: 1,
            created_at: 1000,
            expires_at: None,
        };
        save_git_commit_history_entry(&db, &entry_no_expiry).expect("save entry");
        let cleaned_by_cutoff =
            delete_expired_git_commit_history(&db, 5000, 2000).expect("clean by cutoff");
        assert_eq!(cleaned_by_cutoff, 1);
    }

    #[test]
    fn legacy_project_paths_remain_addressable_without_rewriting_history() {
        let db = setup_test_db();
        let conn = db.connect().unwrap();
        let old = r"c:\fixture\Legacy\";
        conn.execute("INSERT INTO devdock_projects VALUES (?1,'old',0,0,1,1)", [old]).unwrap();
        conn.execute("INSERT INTO devdock_run_history
            (id,project_path,project_name,command_id,command_name,executor,status,started_at,duration_ms)
            VALUES ('v11',?1,'app','id','name','shell','done',0,0)", [old]).unwrap();
        let path = "C:/fixture/Legacy";
        let mut project = list_devdock_projects(&db).unwrap().pop().unwrap();
        assert_eq!(project.path, path);
        project.name = "new".into();
        save_devdock_project_record(&db, &project).unwrap();
        assert_eq!(conn.query_row("SELECT count(*) FROM devdock_projects", [], |row| row.get::<_,i64>(0)).unwrap(), 1);
        assert_eq!(list_devdock_run_history_records(&db, Some(path), 10).unwrap().len(), 1);
        clear_devdock_run_history_records(&db, Some(path)).unwrap();
        remove_devdock_project_record(&db, path).unwrap();
        assert!(list_devdock_projects(&db).unwrap().is_empty());
        assert!(list_devdock_run_history_records(&db, None, 10).unwrap().is_empty());
    }

    #[test]
    fn path_identity_keeps_sensitive_projects_separate_and_resolves_aliases() {
        let db = setup_test_db();
        let project = |path: &str| DevDockProjectRecord {
            path: path.into(), name: "app".into(), is_pinned: false, sort_order: 0, created_at: 1, opened_at: 1,
        };
        for path in ["/fixture/App", "/fixture/app"] {
            save_devdock_project_record(&db, &project(path)).unwrap();
            let conn = db.connect().unwrap();
            conn.execute("INSERT INTO devdock_run_history
                (id,project_path,project_name,command_id,command_name,executor,status,started_at,duration_ms)
                VALUES (?1,?1,'app','id','name','shell','done',0,0)", [path]).unwrap();
        }
        assert_eq!(list_devdock_run_history_records(&db,Some("/fixture/App"),10).unwrap().len(),1);
        clear_devdock_run_history_records(&db,Some("/fixture/App")).unwrap();
        assert_eq!(list_devdock_run_history_records(&db,None,10).unwrap().len(),1);
        remove_devdock_project_record(&db,"/fixture/App").unwrap();
        assert_eq!(list_devdock_projects(&db).unwrap().len(),1);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("App");
        std::fs::create_dir(&root).unwrap();
        let alias = temp.path().join("app");
        let sensitive = !alias.exists();
        if sensitive { std::fs::create_dir(&alias).unwrap(); }
        for entry in [&root, &alias, &root.join(".")] {
            save_devdock_project_record(&db, &project(entry.to_str().unwrap())).unwrap();
        }
        assert_eq!(list_devdock_projects(&db).unwrap().len(), if sensitive { 3 } else { 2 });
    }

    #[test]
    fn saves_lists_and_removes_devdock_projects() {
        let db = setup_test_db();
        let project = DevDockProjectRecord {
            path: "C:/projects/app".to_string(),
            name: "App".to_string(),
            is_pinned: true,
            sort_order: 1,
            created_at: 100,
            opened_at: 200,
        };
        save_devdock_project_record(&db, &project).expect("save project");

        let projects = list_devdock_projects(&db).expect("list projects");
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].name, "App");
        assert!(projects[0].is_pinned);

        remove_devdock_project_record(&db, "C:/projects/app").expect("remove project");
        let projects_empty = list_devdock_projects(&db).expect("list empty");
        assert_eq!(projects_empty.len(), 0);
    }

    #[test]
    fn devdock_diagnostics_are_safe_in_sqlite_and_existing_rows_are_masked_on_read() {
        let db = setup_test_db();
        let record = DevDockRunHistoryRecord {
            config_revision: Some("rev-test".into()), working_directory: Some("web".into()),
            id: "fixture".into(), project_path: "C:/fixture".into(), project_name: "demo".into(),
            command_id: "test".into(), command_name: "build".into(), executor: "python".into(),
            command_preview: Some("python --password='PRIVATE_TEST value'".into()),
            exit_code: Some(7), status: "failed".into(), started_at: 42, duration_ms: 3,
            last_log_line: Some("HTTP 403 Authorization: Bearer PRIVATE_TEST".into()), expires_at: None,
        };
        save_devdock_run_history_record(&db, &record).unwrap();
        let connection = db.connect().unwrap();
        let raw: String = connection.query_row(
            "SELECT command_preview || last_log_line FROM devdock_run_history WHERE id='fixture'",
            [], |row| row.get(0)).unwrap();
        assert!(raw.contains("HTTP 403") && !raw.contains("PRIVATE_TEST"));
        connection.execute("UPDATE devdock_run_history SET command_preview='cmd /home/PRIVATE_TEST/file', last_log_line='token=PRIVATE_TEST'", []).unwrap();
        let entry = list_devdock_run_history_records(&db, None, 1).unwrap().remove(0);
        assert!(!entry.command_preview.unwrap().contains("PRIVATE_TEST"));
        assert!(!entry.last_log_line.unwrap().contains("PRIVATE_TEST"));
        assert_eq!(entry.exit_code, Some(7));
    }

    #[test]
    fn saves_queries_and_cleans_devdock_run_history() {
        let db = setup_test_db();
        let record = DevDockRunHistoryRecord {
            config_revision: Some("rev-test".into()), working_directory: Some("web".into()),
            id: "run-1".to_string(),
            project_path: "C:/projects/app".to_string(),
            project_name: "App".to_string(),
            command_id: "build".to_string(),
            command_name: "Build App".to_string(),
            executor: "npm".to_string(),
            command_preview: Some("npm run build".to_string()),
            exit_code: Some(0),
            status: "succeeded".to_string(),
            started_at: 1000,
            duration_ms: 5200,
            last_log_line: Some("Build succeeded".to_string()),
            expires_at: Some(3000),
        };
        save_devdock_run_history_record(&db, &record).expect("save run history");

        let runs =
            list_devdock_run_history_records(&db, Some("C:/projects/app"), 10).expect("list");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].command_name, "Build App");
        assert_eq!(runs[0].config_revision.as_deref(), Some("rev-test"));
        assert_eq!(runs[0].working_directory.as_deref(), Some("web"));
        assert_eq!(runs[0].status, "succeeded");

        let cleaned = delete_expired_devdock_run_history(&db, 4000, 4000).expect("clean");
        assert_eq!(cleaned, 1);

        let runs_after = list_devdock_run_history_records(&db, None, 10).expect("list after clean");
        assert_eq!(runs_after.len(), 0);

        // 测试即使 expires_at 为 None，但 started_at 早于 cutoff 时也能被清理
        let record_no_expiry = DevDockRunHistoryRecord {
            config_revision: Some("rev-test".into()), working_directory: Some("web".into()),
            id: "run-2".to_string(),
            project_path: "C:/projects/app".to_string(),
            project_name: "App".to_string(),
            command_id: "test".to_string(),
            command_name: "Test App".to_string(),
            executor: "cargo".to_string(),
            command_preview: Some("cargo test".to_string()),
            exit_code: Some(0),
            status: "succeeded".to_string(),
            started_at: 1000,
            duration_ms: 200,
            last_log_line: None,
            expires_at: None,
        };
        save_devdock_run_history_record(&db, &record_no_expiry).expect("save run");
        let cleaned_run_by_cutoff =
            delete_expired_devdock_run_history(&db, 5000, 2000).expect("clean run by cutoff");
        assert_eq!(cleaned_run_by_cutoff, 1);
    }

    #[test]
    fn ai_settings_reject_overwriting_unreadable_main_records() {
        use crate::commands::ai_settings::AiSettings;
        let db = setup_test_db();
        let conn = db.connect().unwrap();
        let empty: AiSettings = serde_json::from_str(r#"{"defaultModelId":"","models":[],"taskModelMap":{}}"#).unwrap();
        for damaged in ["{", r#"{"defaultModelId":"a","taskModelMap":{},"models":[{"id":"a","name":"a","provider":"ollama","model":"a","enabled":true,"baseUrl":"http://localhost","apiKey":"dpapi:v1:invalid"}]}"#] {
            conn.execute("INSERT OR REPLACE INTO app_ai_settings VALUES ('main', ?1, 0)", [damaged]).unwrap();
            assert!(load_ai_settings_from_db(&db).is_err());
            assert!(save_ai_settings_to_db(&db, &empty).is_err());
            let stored: String = conn.query_row("SELECT settings_json FROM app_ai_settings WHERE key='main'", [], |row| row.get(0)).unwrap();
            assert_eq!(stored, damaged);
        }
    }

    #[test]
    fn saves_and_loads_ai_settings() {
        use crate::commands::ai_settings::{AiModelConfig, AiProviderType, AiSettings};
        use std::collections::HashMap;

        let db = setup_test_db();
        let settings = AiSettings {
            default_model_id: "m-1".to_string(),
            models: vec![AiModelConfig {
                id: "m-1".to_string(),
                name: "GPT-4o".to_string(),
                provider: AiProviderType::OpenaiCompatible,
                base_url: "https://api.openai.com/v1".to_string(),
                api_key: Some("sk-test".to_string()),
                model: "gpt-4o".to_string(),
                enabled: true,
            }],
            task_model_map: HashMap::new(),
        };

        migrate_ai_settings_if_empty(&db, &settings).expect("save ai settings");
        {
            let connection = db.connect().expect("inspect stored settings");
            let stored: String = connection
                .query_row(
                    "SELECT settings_json FROM app_ai_settings WHERE key='main'",
                    [],
                    |row| row.get(0),
                )
                .expect("read stored settings");
            assert!(!stored.contains("sk-test"));
            assert!(stored.contains("vault:v1:"));
        }
        let loaded = load_ai_settings_from_db(&db).expect("load ai settings");
        assert!(loaded.is_some());
        let loaded = loaded.unwrap();
        assert_eq!(loaded.default_model_id, "m-1");
        assert_eq!(loaded.models.len(), 1);
        assert_eq!(loaded.models[0].name, "GPT-4o");
        assert!(matches_legacy(&loaded, &settings).unwrap());
    }

    #[test]
    fn manages_codex_report_templates() {
        let db = setup_test_db();
        let templates = list_codex_report_templates(&db).expect("list templates");
        assert_eq!(templates.len(), 3);
        assert_eq!(templates[0].id, "builtin-standard");

        let custom = CodexReportPromptTemplate {
            id: "custom-1".to_string(),
            name: "周报总结".to_string(),
            content: "周报 Prompt".to_string(),
            is_builtin: false,
            sort_order: 10,
            created_at: 1000,
            updated_at: 1000,
        };
        save_codex_report_template(&db, &custom).expect("save custom");

        let after_save = list_codex_report_templates(&db).expect("list after save");
        assert_eq!(after_save.len(), 4);

        // 内置模板不允许删除
        let del_builtin = delete_codex_report_template(&db, "builtin-standard");
        assert!(del_builtin.is_err());

        // 自定义模板可以删除
        delete_codex_report_template(&db, "custom-1").expect("delete custom");
        let after_del = list_codex_report_templates(&db).expect("list after del");
        assert_eq!(after_del.len(), 3);

        // 重置内置模板
        let reset = reset_builtin_codex_report_templates(&db).expect("reset");
        assert_eq!(reset.len(), 3);
    }
}
