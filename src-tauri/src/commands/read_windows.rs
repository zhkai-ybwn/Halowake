//! Secondary views receive one selection from the native window owner.
//! Paths in URLs, route state and JavaScript events never confer authority.
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
use tauri::{
    ipc::Channel, DragDropEvent, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

const DENIED: &str = "WINDOW_SCOPE_DENIED: 当前窗口没有该对象的读取权限。请从主窗口重新打开。";

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Staged,
    Unstaged,
    Head,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Target {
    Log {
        repo_path: String,
        file_path: String,
        branch: String,
    },
    WorkingTree {
        repo_path: String,
        file_path: String,
        mode: Mode,
    },
    Commit {
        repo_path: String,
        file_path: String,
        hash: String,
    },
    Markdown {
        file_path: String,
    },
}

impl Target {
    fn label(&self) -> &'static str {
        match self {
            Self::Log { .. } => "git-log",
            Self::Commit { .. } | Self::WorkingTree { .. } => "git-diff",
            Self::Markdown { .. } => "markdown-preview",
        }
    }

    fn object(&self) -> Result<PathBuf, String> {
        let (repo, file) = match self {
            Self::Markdown { file_path } => {
                let path = Path::new(file_path);
                let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
                if !matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "md" | "markdown" | "mdown" | "mkd" | "txt"
                ) || !path.is_file()
                {
                    return Err(DENIED.into());
                }
                return path.canonicalize().map_err(|_| DENIED.into());
            }
            Self::Log {
                repo_path,
                file_path,
                ..
            }
            | Self::WorkingTree {
                repo_path,
                file_path,
                ..
            }
            | Self::Commit {
                repo_path,
                file_path,
                ..
            } => (Path::new(repo_path), file_path),
        };
        if !repo.is_dir()
            || file.trim() != file
            || file.contains('\0')
            || (file.is_empty() && !matches!(self, Self::Log { .. }))
            || Path::new(file)
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(DENIED.into());
        }
        if let Self::Commit { hash, .. } = self {
            if !matches!(hash.len(), 40 | 64) || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(DENIED.into());
            }
        }
        repo.canonicalize().map_err(|_| DENIED.into())
    }
}

struct Grant {
    target: Arc<Target>,
    object: PathBuf,
    channel: Option<Channel<Target>>,
    commits: HashSet<String>,
    details: HashMap<String, HashSet<String>>,
}

impl Grant {
    fn check_object(&self) -> Result<(), String> {
        if self.target.object()? == self.object {
            Ok(())
        } else {
            Err(DENIED.into())
        }
    }

    fn permits_diff(&self, next: &Target) -> bool {
        match (self.target.as_ref(), next) {
            (
                Target::Log {
                    repo_path,
                    file_path,
                    ..
                },
                Target::Commit {
                    repo_path: repo,
                    hash,
                    file_path: file,
                },
            ) => {
                repo_path == repo
                    && (file_path.is_empty() || file_path == file)
                    && self
                        .details
                        .get(hash)
                        .is_some_and(|paths| paths.contains(file))
            }
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct ReadWindows(Mutex<HashMap<&'static str, Grant>>);

// A new selection always gets a new identity, even after switching back to A.
pub type Ticket = Option<Arc<Target>>;

impl ReadWindows {
    fn lock(&self) -> Result<MutexGuard<'_, HashMap<&'static str, Grant>>, String> {
        self.0.lock().map_err(|_| DENIED.to_owned())
    }

    pub(crate) fn set(&self, caller: &str, target: Target) -> Result<(), String> {
        let mut grants = self.lock()?;
        match caller {
            "main" => (),
            "git-log" => {
                let log = grants.get("git-log").ok_or(DENIED)?;
                if !log.permits_diff(&target) {
                    return Err(DENIED.into());
                }
                log.check_object()?;
            }
            _ => return Err(DENIED.into()),
        }
        let label = target.label();
        let object = target.object()?;
        let target = if matches!(target, Target::Markdown { .. }) {
            Target::Markdown {
                file_path: super::markdown::clean_path_string(&object),
            }
        } else {
            target
        };
        let channel = grants.remove(label).and_then(|g| g.channel);
        let grant = Grant {
            target: Arc::new(target),
            object,
            channel,
            commits: HashSet::new(),
            details: HashMap::new(),
        };
        let result = grant
            .channel
            .as_ref()
            .map(|ch| ch.send((*grant.target).clone()))
            .transpose();
        grants.insert(label, grant);
        result.map(|_| ()).map_err(|e| e.to_string())
    }

    pub(crate) fn revoke(&self, label: &str) {
        if let Ok(mut grants) = self.lock() {
            grants.remove(label);
        }
    }

    pub(crate) fn check(&self, label: &str, target: &Target) -> Result<(), String> {
        if label == "main" {
            return Ok(());
        }
        let grants = self.lock()?;
        let grant = grants.get(label).ok_or(DENIED)?;
        if label != target.label() || grant.target.as_ref() != target {
            return Err(DENIED.into());
        }
        grant.check_object()
    }

    pub(crate) fn log_ticket(
        &self,
        label: &str,
        repo: &str,
        file: Option<&str>,
    ) -> Result<Ticket, String> {
        if label == "main" {
            return Ok(None);
        }
        let grants = self.lock()?;
        let grant = grants.get(label).ok_or(DENIED)?;
        if !matches!(grant.target.as_ref(), Target::Log { repo_path, file_path, .. }
            if repo_path == repo && file_path == file.unwrap_or_default())
        {
            return Err(DENIED.into());
        }
        grant.check_object()?;
        Ok(Some(grant.target.clone()))
    }

    pub(crate) fn detail_ticket(
        &self,
        label: &str,
        repo: &str,
        hash: &str,
    ) -> Result<Ticket, String> {
        if label == "main" {
            return Ok(None);
        }
        let grants = self.lock()?;
        let grant = grants.get(label).ok_or(DENIED)?;
        if !matches!(grant.target.as_ref(), Target::Log { repo_path, .. } if repo_path == repo)
            || !grant.commits.contains(hash)
        {
            return Err(DENIED.into());
        }
        grant.check_object()?;
        Ok(Some(grant.target.clone()))
    }

    fn update_log(&self, ticket: &Ticket, update: impl FnOnce(&mut Grant)) -> Result<(), String> {
        let Some(target) = ticket else { return Ok(()) };
        let mut grants = self.lock()?;
        let log = grants.get_mut("git-log").ok_or(DENIED)?;
        if !Arc::ptr_eq(&log.target, target) {
            return Err(DENIED.into());
        }
        log.check_object()?;
        update(log);
        Ok(())
    }

    pub(crate) fn record_log(
        &self,
        ticket: &Ticket,
        commits: impl IntoIterator<Item = String>,
    ) -> Result<(), String> {
        self.update_log(ticket, |log| {
            log.commits = commits.into_iter().collect();
            log.details.clear();
        })
    }

    pub(crate) fn record_detail(
        &self,
        ticket: &Ticket,
        hash: &str,
        paths: impl IntoIterator<Item = String>,
    ) -> Result<(), String> {
        self.update_log(ticket, |log| {
            if log.commits.contains(hash) {
                log.details
                    .insert(hash.to_owned(), paths.into_iter().collect());
            }
        })
    }
}

#[tauri::command]
pub fn read_window_request(window: WebviewWindow, channel: Channel<Target>) -> Result<(), String> {
    let state = window.state::<ReadWindows>();
    let mut grants = state.lock()?;
    let grant = grants.get_mut(window.label()).ok_or(DENIED)?;
    grant.check_object()?;
    channel
        .send((*grant.target).clone())
        .map_err(|e| e.to_string())?;
    grant.channel = Some(channel);
    Ok(())
}

#[tauri::command]
pub async fn open_read_window(window: WebviewWindow, target: Target) -> Result<(), String> {
    let (route, title, width, height, min_width, min_height) = match &target {
        Target::Log { .. } => ("log", "Git Log", 1200., 800., 900., 600.),
        Target::Markdown { .. } => ("preview", "Markdown", 1160., 820., 640., 480.),
        _ => ("diff", "Git Diff", 1200., 800., 900., 600.),
    };
    let app = window.app_handle();
    let label = target.label();
    let state = app.state::<ReadWindows>();
    state.set(window.label(), target)?;
    if let Some(current) = app.get_webview_window(label) {
        return current.set_focus().map_err(|e| e.to_string());
    }
    let created = WebviewWindowBuilder::new(
        app,
        label,
        WebviewUrl::App(format!("index.html#/{route}").into()),
    )
    .title(format!("Halowake - {title}"))
    .inner_size(width, height)
    .min_inner_size(min_width, min_height)
    .center()
    .on_navigation(|url| {
        let origin = (url.scheme(), url.host_str(), url.port());
        matches!(
            origin,
            ("tauri", Some("localhost"), None) | ("http" | "https", Some("tauri.localhost"), None)
        ) || (cfg!(debug_assertions) && origin == ("http", Some("localhost"), Some(5173)))
    })
    .build()
    .map_err(|error| {
        if app.get_webview_window(label).is_none() {
            state.revoke(label);
        }
        error.to_string()
    })?;
    let handle = app.clone();
    created.on_window_event(move |event| {
        let scopes = handle.state::<ReadWindows>();
        match event {
            WindowEvent::Destroyed => scopes.revoke(label),
            // Only the native drop event can replace a preview's grant.
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. })
                if label == "markdown-preview" =>
            {
                if let [path] = paths.as_slice() {
                    if let Some(file) = path.to_str() {
                        let _ = scopes.set(
                            "main",
                            Target::Markdown {
                                file_path: file.to_owned(),
                            },
                        );
                    }
                }
            }
            _ => (),
        }
    });
    Ok(())
}
