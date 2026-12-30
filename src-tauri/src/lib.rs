#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub mod ai;
pub mod commands;
mod diagnostics;
mod project_path;
pub mod git;
pub mod storage;

use tauri::{menu::{MenuBuilder, MenuItem}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}, Emitter, Manager};

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let mut initial_file: Option<String> = None;
    for arg in args.into_iter().skip(1) {
        if !arg.starts_with('-') {
            let p = std::path::Path::new(&arg);
            if p.exists() && p.is_file() {
                let canonical = p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
                let raw = canonical.to_string_lossy().to_string();
                let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string();
                initial_file = Some(clean);
                break;
            }
        }
    }
    let launch_state = commands::markdown::AppLaunchState {
        initial_file: std::sync::Mutex::new(initial_file),
    };

    tauri::Builder::default()
        .manage(launch_state)
        .manage(commands::read_windows::ReadWindows::default())
        .manage(commands::storage::cleanup::Pending::default())
        .manage(commands::project_process::ProjectProcessState::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_log::Builder::default()
                .level(log::LevelFilter::Info)
                .max_file_size(1_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3))
                .build(),
        )
        .setup(|app| {
            let database = match storage::AppDatabase::open(app.handle()) {
                Ok(database) => database,
                Err(error) if error.starts_with("DB_") => {
                    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.hide();
                    }
                    let handle = app.handle().clone();
                    app.dialog().message(error)
                        .title("Halowake 无法打开数据库")
                        .kind(MessageDialogKind::Error)
                        .show(move |_| handle.exit(1));
                    return Ok(());
                }
                Err(error) => return Err(std::io::Error::other(error).into()),
            };
            app.manage(database);
            if let Some(window) = app.get_webview_window("main") {
                window.set_icon(tauri::include_image!("icons/window-icon.png"))?;
            }

            let (show_label, exit_label) = tray_labels("zh-CN")?;
            let show = MenuItem::with_id(app, "show", show_label, true, None::<&str>)?;
            let exit = MenuItem::with_id(app, "exit", exit_label, true, None::<&str>)?;
            let menu = MenuBuilder::new(app).item(&show).separator().item(&exit).build()?;
            app.manage(TrayLabels { show, exit });
            TrayIconBuilder::with_id("halowake-tray")
                .icon(tauri::include_image!("icons/window-icon.png"))
                .tooltip("Halowake")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main_window(app),
                    "exit" => request_application_exit(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(event, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_tray_locale,
            commands::read_windows::open_read_window,
            commands::read_windows::read_window_request,
            commands::git::load_git_snapshot,
            commands::git::load_git_file_stats,
            commands::git::load_git_file_diff,
            commands::git::load_git_file_head_diff,
            commands::git::commit_git_changes,
            commands::git::fetch_git_changes,
            commands::git::sync_git_status,
            commands::git::push_git_changes,
            commands::git::pull_git_changes,
            commands::git::rebase_git_changes,
            commands::git::configure_git_origin,
            commands::git::repair_git_upstream,
            commands::git::open_git_file_external,
            commands::git::mark_git_files_resolved,
            commands::git::revert_git_file,
            commands::git::stage_git_files,
            commands::git::unstage_git_files,
            commands::git::load_git_branches,
            commands::git::create_git_branch,
            commands::git::switch_git_branch,
            commands::git::checkout_git_remote_branch,
            commands::git::merge_git_branch,
            commands::git::delete_git_branch,
            commands::git::set_git_branch_upstream,
            commands::git::init_git_repository,
            commands::git::clone_git_repository,
            commands::git::abort_git_merge,
            commands::git::continue_git_merge,
            commands::git::continue_git_rebase,
            commands::git::abort_git_rebase,
            commands::git::load_git_log,
            commands::git::load_git_commit_detail,
            commands::git::load_git_commit_file_diff,
            commands::git::ensure_git_project_profile,
            commands::git::load_git_project_profile,
            commands::git::save_git_project_profile,
            commands::git::build_git_commit_prompt,
            commands::git::generate_git_ai_analysis,
            commands::git::generate_git_ai_analysis_from_prompt,
            commands::git::cancel_git_ai_analysis,
            commands::git::test_ai_model_connection,
            commands::git::load_git_commit_history,
            commands::git::save_git_commit_history,
            commands::git::clear_git_commit_history,
            commands::ai_settings::load_ai_settings,
            commands::ai_settings::save_ai_settings,
            commands::ai_settings::verify_legacy_ai_settings,
            commands::ai_settings::set_model_secret,
            commands::codex_report::load_codex_projects,
            commands::codex_report::load_codex_report_sessions,
            commands::codex_report::detect_installed_ai_tools,
            commands::codex_report_template::load_codex_report_templates,
            commands::codex_report_template::save_codex_report_template,
            commands::codex_report_template::delete_codex_report_template,
            commands::codex_report_template::reset_builtin_codex_report_templates,
            commands::project::load_project_manifest,
            commands::project::load_project_config,
            commands::project::validate_project_config,
            commands::project::save_project_config_command,
            commands::project::discover_project_commands,
            commands::project::load_devdock_projects,
            commands::project::save_devdock_project,
            commands::project::remove_devdock_project,
            commands::project::load_devdock_run_history,
            commands::project::clear_devdock_run_history,
            commands::project_process::start_project_command,
            commands::project_process::start_project_process,
            commands::project_process::list_project_processes,
            commands::project_process::update::download_project_update,
            commands::project_process::update::discard_project_update,
            commands::project_process::update::install_project_update,
            commands::project_process::stop_project_process,
            commands::project_process::stop_all_project_processes,
            commands::project_process::cancel_project_process_exit,
            commands::project_process::restart_project_process,
            commands::project_process::load_project_process_logs,
            commands::project_process::open_project_url,
            commands::project_process::check_pid_alive,
            commands::project_process::find_processes_by_port,
            commands::project_process::kill_process_by_pid,
            commands::storage::load_storage_settings,
            commands::storage::save_storage_settings,
            commands::storage::get_storage_overview,
            commands::storage::preview_storage_cleanup,
            commands::storage::run_storage_cleanup,
            commands::agent_storage::scan_agent_storage,
            commands::agent_storage::clear_agent_cache,
            commands::markdown::read_markdown_file,
            commands::markdown::get_markdown_file_metadata,
            commands::markdown::get_initial_markdown_file,
            commands::markdown::open_markdown_in_editor,
            commands::skills::scan_agent_skills,
            commands::skills::check_agent_skills_updates,
            commands::skills::update_agent_skill,
            commands::skills::open_skill_folder,
            commands::skills::resolve_skill_revision,
            commands::skills::install_agent_skill,
            commands::skills::list_skill_install_history,
            commands::skills::uninstall_agent_skill,
            commands::skill_registry::load_skill_registry,
            commands::skill_registry::save_skill_registry,
            commands::skill_registry::search_skill_registry,
            commands::skill_registry::rebuild_skill_registry_fts,
            log_frontend_error
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

struct TrayLabels {
    show: MenuItem<tauri::Wry>,
    exit: MenuItem<tauri::Wry>,
}

fn tray_labels(locale: &str) -> Result<(&'static str, &'static str), &'static str> {
    match locale {
        "zh-CN" => Ok(("显示 Halowake", "退出并停止全部进程")),
        "en-US" => Ok(("Show Halowake", "Quit and stop all processes")),
        _ => Err("UNSUPPORTED_LOCALE"),
    }
}

#[tauri::command]
fn set_tray_locale(labels: tauri::State<'_, TrayLabels>, locale: String) -> Result<(), String> {
    let (show, exit) = tray_labels(&locale)?;
    labels.show.set_text(show).map_err(|e| e.to_string())?;
    labels.exit.set_text(exit).map_err(|e| e.to_string())
}

#[tauri::command]
fn log_frontend_error(context: String, message: String) {
    let context = diagnostics::diagnostic(&context).chars().take(100).collect::<String>();
    log::error!("frontend [{}]: {}", context, diagnostics::diagnostic(&message));
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn request_application_exit(app: &tauri::AppHandle) {
    show_main_window(app);
    let _ = app.emit("lumina://request-exit", ());
}

#[cfg(test)]
mod window_tests {
    use serde_json::Value;
    use std::collections::BTreeSet;

    #[test]
    fn tray_uses_supported_locales_and_describes_shutdown() {
        assert_eq!(super::tray_labels("en-US").unwrap(), ("Show Halowake", "Quit and stop all processes"));
        assert_eq!(super::tray_labels("zh-CN").unwrap(), ("显示 Halowake", "退出并停止全部进程"));
        assert!(super::tray_labels("unknown").is_err());
    }

    #[cfg(not(dev))]
    #[test]
    fn production_context_contains_offline_notices_and_manifest() {
        use ring::digest::{digest, SHA256};
        use tauri::utils::assets::AssetKey;
        let context: tauri::Context<tauri::Wry> = tauri::generate_context!();
        let data = context.assets().get(&AssetKey::from("third-party-manifest.json"))
            .expect("no bundled notice manifest");
        let manifest: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
        let text = manifest["noticesText"].as_str().expect("missing UTF-8 notice body");
        let sha = digest(&SHA256, text.as_bytes()).as_ref().iter()
            .map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(manifest["noticesSha256"], sha);
        for item in ["Solar by 480 Design", "Material Design Icons by Pictogrammers",
                     "Apache License", "Mozilla Public License", "creativecommons.org/licenses/by/4.0/"] {
            assert!(text.contains(item), "missing {item}");
        }
    }

    #[test]
    fn every_registered_command_has_an_explicit_window_policy() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let read_json = |file: &str| -> Value {
            serde_json::from_slice(&std::fs::read(root.join(file)).expect("required ACL file")).unwrap()
        };
        let main = read_json("capabilities/default.json");
        assert_eq!(main["windows"], serde_json::json!(["main"]));
        assert!(main["permissions"].as_array().unwrap().iter().any(|name| name == "main-commands"));
        let updater = main["permissions"].as_array().unwrap().iter()
            .filter_map(Value::as_str).filter(|permission| permission.starts_with("updater:")).collect::<Vec<_>>();
        assert_eq!(updater, ["updater:allow-check"]);
        let permissions = read_json("permissions/windows.json");
        let allowed = |id: &str| -> BTreeSet<String> {
            let group = permissions["permission"].as_array().unwrap().iter()
                .find(|group| group["identifier"] == id).unwrap();
            group["commands"]["allow"].as_array().unwrap().iter()
                .map(|name| name.as_str().unwrap().to_owned()).collect()
        };
        let registered = include_str!("lib.rs").split_once("tauri::generate_handler![").unwrap().1
            .split_once("])").unwrap().0.split(',').map(str::trim).filter(|s| !s.is_empty())
            .map(|s| s.rsplit("::").next().unwrap().to_string()).collect::<BTreeSet<_>>();
        let mut expected = allowed("main-commands");
        expected.insert("read_window_request".into());
        assert_eq!(registered, expected);
        assert!(!allowed("main-commands").contains("read_window_request"));
        for (file, label, group, commands) in [
            ("diff", "git-diff", "diff-reads", vec!["read_window_request", "load_git_file_diff", "load_git_file_head_diff", "load_git_commit_file_diff"]),
            ("log", "git-log", "log-reads", vec!["read_window_request", "load_git_log", "load_git_commit_detail", "open_read_window"]),
            ("preview", "markdown-preview", "preview-reads", vec!["read_window_request", "read_markdown_file", "get_markdown_file_metadata"]),
        ] {
            let cap = read_json(&format!("capabilities/{file}-window.json"));
            assert_eq!(cap["windows"], serde_json::json!([label]));
            assert!(cap.get("remote").is_none());
            let grants = cap["permissions"].as_array().unwrap();
            assert!(grants.iter().any(|value| value == group));
            for value in grants {
                let id = value.as_str().unwrap();
                assert_eq!(id, group);
            }
            assert_eq!(allowed(group), commands.into_iter().map(String::from).collect());
        }
    }

    #[test]
    fn read_scopes_bind_each_view_to_its_current_object() {
        use crate::commands::read_windows::{ReadWindows, Target, Mode};
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().display().to_string();
        let make_diff = |path: &str, mode| Target::WorkingTree {
            repo_path: repo.clone(), file_path: path.into(), mode,
        };
        let scopes = ReadWindows::default();
        let diff = make_diff("a.md", Mode::Staged);
        assert!(scopes.check("git-diff", &diff).is_err());
        assert!(scopes.set("git-log", diff.clone()).is_err());
        assert!(scopes.set("main", make_diff("../outside", Mode::Staged)).is_err());
        scopes.set("main", diff.clone()).unwrap();
        assert!(scopes.check("git-diff", &diff).is_ok());
        assert!(scopes.check("git-log", &diff).is_err());
        assert!(scopes.check("git-diff", &make_diff("b.md", Mode::Staged)).is_err());
        assert!(scopes.check("git-diff", &make_diff("a.md", Mode::Head)).is_err());
        scopes.set("main", make_diff("b.md", Mode::Staged)).unwrap();
        assert!(scopes.check("git-diff", &diff).is_err());
        scopes.revoke("git-diff");
        assert!(scopes.check("git-diff", &make_diff("b.md", Mode::Staged)).is_err());
        let file = root.path().join("file.md");
        let other = root.path().join("private.md");
        std::fs::write(&file, "public").unwrap();
        std::fs::write(&other, "private").unwrap();
        let markdown = |path: &std::path::Path| Target::Markdown { file_path: crate::commands::markdown::clean_path_string(&path.canonicalize().unwrap()) };
        assert!(scopes.set("markdown-preview", markdown(&file)).is_err());
        scopes.set("main", markdown(&file)).unwrap();
        assert!(scopes.check("markdown-preview", &markdown(&file)).is_ok());
        assert!(scopes.check("markdown-preview", &markdown(&other)).is_err());
        assert!(scopes.check("markdown-preview-extra", &markdown(&file)).is_err());
    }

    #[test]
    fn history_can_only_delegate_paths_in_returned_commits_and_rejects_stale_results() {
        use crate::commands::read_windows::{ReadWindows, Target};
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().display().to_string();
        let other = tempfile::tempdir().unwrap();
        let scopes = ReadWindows::default();
        let log = Target::Log { repo_path: repo.clone(), file_path: "a.md".into(), branch: "main".into() };
        let hash = "a".repeat(40);
        let commit = |path: &str| Target::Commit { repo_path: repo.clone(), file_path: path.into(), hash: hash.clone() };
        scopes.set("main", log.clone()).unwrap();
        assert!(scopes.log_ticket("git-log", &repo, Some("b.md")).is_err());
        assert!(scopes.log_ticket("git-log", &other.path().display().to_string(), Some("a.md")).is_err());
        assert!(scopes.detail_ticket("git-log", &repo, &hash).is_err());
        let ticket = scopes.log_ticket("git-log", &repo, Some("a.md")).unwrap();
        scopes.record_log(&ticket, [hash.clone()]).unwrap();
        assert!(scopes.detail_ticket("git-log", &repo, "HEAD").is_err());
        let detail = scopes.detail_ticket("git-log", &repo, &hash).unwrap();
        assert!(scopes.set("git-log", commit("a.md")).is_err());
        scopes.record_detail(&detail, &hash, ["a.md".to_string()]).unwrap();
        assert!(scopes.set("git-log", commit("b.md")).is_err());
        scopes.set("git-log", commit("a.md")).unwrap();
        assert!(scopes.check("git-diff", &commit("a.md")).is_ok());
        scopes.set("main", log).unwrap();
        assert!(scopes.record_log(&ticket, [hash.clone()]).is_err());
        assert!(scopes.record_detail(&detail, &hash, ["a.md".to_string()]).is_err());
        assert!(scopes.set("git-log", commit("a.md")).is_err());
    }
}
