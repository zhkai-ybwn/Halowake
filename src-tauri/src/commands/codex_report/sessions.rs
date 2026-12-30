//! Shared report rules. Adapters read provider-specific records, then use these
//! routines for project identity, time bounds and joining resumed sessions.
use super::{CodexReportSession, SessionDraft};
use chrono::{DateTime, SecondsFormat, Utc};
use std::collections::HashMap;

pub fn normalize_project_path(raw: &str) -> String {
    let mut p = raw.trim().replace('/', "\\");
    if let Some(stripped) = p.strip_prefix("file:\\\\\\") {
        p = stripped.to_string();
    } else if let Some(stripped) = p.strip_prefix("file:\\\\") {
        p = stripped.to_string();
    } else if let Some(stripped) = p.strip_prefix("file:\\") {
        p = stripped.to_string();
    }
    p = p.replace("%3A", ":").replace("%3a", ":");

    let unc = p.starts_with("\\\\");
    while p.contains("\\\\") {
        p = p.replace("\\\\", "\\");
    }

    if unc {
        p.insert(0, '\\');
    }
    if p.len() >= 2 && p.chars().nth(1) == Some(':') {
        let drive = p.chars().next().unwrap().to_ascii_uppercase();
        p = format!("{}{}", drive, &p[1..]);
    }
    while p.len() > 3 && p.ends_with('\\') {
        p.pop();
    }
    p
}

pub(super) fn canonical_timestamp(timestamp: &str) -> Option<String> {
    DateTime::parse_from_rfc3339(timestamp).ok().map(|ts| {
        ts.with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Millis, true)
    })
}

pub(super) fn report_project_key(cwd: &str) -> String {
    let normalized = normalize_project_path(cwd);
    if normalized.as_bytes().get(1) == Some(&b':') || normalized.starts_with("\\\\") {
        normalized.to_lowercase()
    } else {
        normalized
    }
}

pub(super) fn merge_sessions(sessions: Vec<CodexReportSession>) -> Vec<CodexReportSession> {
    let mut merged: HashMap<(String, String, Option<String>), CodexReportSession> = HashMap::new();
    for session in sessions {
        let key = (
            session.provider.clone(),
            session.id.clone(),
            session.cwd.as_deref().map(report_project_key),
        );
        if let Some(existing) = merged.get_mut(&key) {
            if session.started_at < existing.started_at {
                existing.started_at = session.started_at;
            }
            if session.ended_at > existing.ended_at {
                existing.ended_at = session.ended_at;
            }
            existing.user_messages.extend(session.user_messages);
            existing
                .assistant_messages
                .extend(session.assistant_messages);
        } else {
            merged.insert(key, session);
        }
    }
    let mut sessions: Vec<_> = merged.into_values().collect();
    for session in &mut sessions {
        session.user_messages = deduplicate(std::mem::take(&mut session.user_messages));
        session.assistant_messages = deduplicate(std::mem::take(&mut session.assistant_messages));
    }
    sessions.sort_by(|a, b| {
        b.started_at
            .cmp(&a.started_at)
            .then_with(|| a.provider.cmp(&b.provider))
            .then_with(|| a.id.cmp(&b.id))
    });
    sessions
}

pub(super) fn is_in_range(timestamp: &str, from: &str, to: &str) -> bool {
    match (
        DateTime::parse_from_rfc3339(timestamp),
        DateTime::parse_from_rfc3339(from),
        DateTime::parse_from_rfc3339(to),
    ) {
        (Ok(timestamp), Ok(from), Ok(to)) => timestamp >= from && timestamp <= to,
        _ => false,
    }
}

pub(super) fn update_bounds(draft: &mut SessionDraft, timestamp: &str) {
    let Some(canonical) = canonical_timestamp(timestamp) else {
        return;
    };
    let timestamp = canonical.as_str();
    if draft.started_at.is_empty() || timestamp < draft.started_at.as_str() {
        draft.started_at = timestamp.to_string();
    }
    if draft.ended_at.is_empty() || timestamp > draft.ended_at.as_str() {
        draft.ended_at = timestamp.to_string();
    }
}

pub(super) fn get_project_name(cwd: &str) -> String {
    let normalized = normalize_project_path(cwd);
    // Normalized session paths use backslashes even on macOS and Linux.
    normalized
        .rsplit('\\')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(cwd)
        .to_string()
}

pub(super) fn finalize_draft(
    mut draft: SessionDraft,
    from: &str,
    to: &str,
) -> Option<CodexReportSession> {
    if draft.user_messages.is_empty() && draft.assistant_messages.is_empty() {
        return None;
    }
    if draft.ended_at.is_empty() {
        draft.ended_at = draft.started_at.clone();
    }
    if draft.started_at.is_empty() {
        draft.started_at = draft.ended_at.clone();
    }
    if !is_in_range(&draft.ended_at, from, to) && !is_in_range(&draft.started_at, from, to) {
        return None;
    }

    let project_name = if !draft.project_name.is_empty() {
        draft.project_name
    } else {
        get_project_name(draft.cwd.as_deref().unwrap_or("未识别项目"))
    };

    Some(CodexReportSession {
        id: draft.id,
        provider: draft.provider,
        started_at: draft.started_at,
        ended_at: draft.ended_at,
        cwd: draft.cwd,
        project_name,
        user_messages: deduplicate(draft.user_messages),
        assistant_messages: deduplicate(draft.assistant_messages),
    })
}

fn deduplicate(messages: Vec<String>) -> Vec<String> {
    let mut unique = Vec::new();
    for message in messages {
        if !unique.iter().any(|existing| existing == &message) {
            unique.push(message);
        }
    }
    unique
}
