//! Query candidates on the caller's read snapshot. Filtering and truncation
//! happen before scoring, while pagination applies to the final ranked result.
use rusqlite::{params, Connection};
use std::collections::HashSet;

use super::{
    SkillRegistryCandidateRow, SkillRegistryFilter, SkillSearchHit, SkillSearchRequest,
    MAX_SEARCH_CANDIDATES,
};

pub(super) enum Source<'a> {
    Browse,
    FullText(&'a str),
    Substring(&'a str),
}

fn selected(value: Option<&str>) -> Option<&str> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
}

pub(super) fn collect(
    connection: &Connection,
    request: &SkillSearchRequest,
    source: Source<'_>,
) -> Result<(Vec<SkillRegistryCandidateRow>, bool), String> {
    let (expression, substring) = match source {
        Source::Browse => (None, None),
        Source::FullText(expr) => (Some(expr), None),
        Source::Substring(query) => (None, Some(query)),
    };
    let allowed: Option<HashSet<String>> = request
        .allowed_ids
        .as_ref()
        .map(|ids| ids.iter().cloned().collect());
    let filter = SkillRegistryFilter {
        stage: selected(request.stage.as_deref()),
        category: selected(request.category.as_deref()),
        allowed_ids: allowed.as_ref(),
        limit: MAX_SEARCH_CANDIDATES + 1,
    };
    let mut rows = ranked_candidates(
        connection,
        expression,
        &filter,
        request.sort.as_deref() == Some("popular"),
        substring,
    )?;
    let truncated = rows.len() > MAX_SEARCH_CANDIDATES;
    rows.truncate(MAX_SEARCH_CANDIDATES);
    Ok((rows, truncated))
}

pub(super) fn page<T>(request: &SkillSearchRequest, ranked: Vec<T>) -> (Vec<T>, usize, bool) {
    let total = ranked.len();
    let offset = request.offset.unwrap_or(0);
    let limit = request.limit.unwrap_or(500).max(1);
    let more = offset.saturating_add(limit) < total;
    let items = ranked.into_iter().skip(offset).take(limit).collect();
    (items, total, more)
}

pub(super) fn catalog_page(
    request: &SkillSearchRequest,
    mut hits: Vec<SkillSearchHit>,
) -> (Vec<SkillSearchHit>, usize, bool) {
    match request.sort.as_deref() {
        Some("name") => {
            hits.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        }
        Some("popular") => {} // Already ordered by the indexed star count, name and ID.
        _ => {
            hits.sort_by(|a, b| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
    }
    page(request, hits)
}

// Apply star order before bounding the working set. In fallback mode the
// substring predicate must run before counting the look-ahead row too.
pub(super) fn ranked_candidates(
    connection: &Connection,
    fts_match_expr: Option<&str>,
    filter: &SkillRegistryFilter<'_>,
    popular: bool,
    substring: Option<&str>,
) -> Result<Vec<SkillRegistryCandidateRow>, String> {
    let limit = if filter.limit == 0 { 200 } else { filter.limit };
    let match_expr = fts_match_expr.map(str::trim).filter(|s| !s.is_empty());

    let mut out = Vec::new();
    if let Some(expr) = match_expr {
        let mut statement = connection
            .prepare_cached(
                "SELECT
                    e.id, e.name, e.title_zh, e.description, e.stage, e.category,
                    e.tags_text, e.guide_text, e.repo_key, e.repo_stars, e.spec_score,
                    e.payload_json,
                    bm25(skill_registry_fts, 10.0, 8.0, 6.0, 4.0, 1.0) AS raw_bm25
                 FROM skill_registry_fts
                 JOIN skill_registry_entries e ON e.rowid = skill_registry_fts.rowid
                 WHERE skill_registry_fts MATCH ?1
                   AND (?2 IS NULL OR e.stage = ?2)
                   AND (?3 IS NULL OR e.category = ?3)
                 ORDER BY CASE WHEN ?4 THEN e.repo_stars END DESC, raw_bm25 ASC,
                          CASE WHEN ?4 THEN e.name END, CASE WHEN ?4 THEN e.id END, e.rowid ASC",
            )
            .map_err(|error| format!("准备 FTS 技能候选查询失败: {error}"))?;

        let rows = statement
            .query_map(
                params![expr, filter.stage, filter.category, popular],
                |row| {
                    Ok(SkillRegistryCandidateRow {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        title_zh: row.get(2)?,
                        description: row.get(3)?,
                        stage: row.get(4)?,
                        category: row.get(5)?,
                        tags_text: row.get(6)?,
                        guide_text: row.get(7)?,
                        repo_key: row.get(8)?,
                        repo_stars: row.get(9)?,
                        spec_score: row.get(10)?,
                        payload_json: row.get(11)?,
                        bm25_raw: row.get(12)?,
                    })
                },
            )
            .map_err(|error| format!("执行 FTS 技能候选查询失败: {error}"))?;

        for row in rows {
            let candidate = row.map_err(|error| format!("读取 FTS 技能候选失败: {error}"))?;
            if let Some(allowed) = filter.allowed_ids {
                if !allowed.contains(&candidate.id) {
                    continue;
                }
            }
            out.push(candidate);
            if out.len() >= limit {
                break;
            }
        }
    } else {
        let mut statement = connection
            .prepare_cached(
                "SELECT
                    e.id, e.name, e.title_zh, e.description, e.stage, e.category,
                    e.tags_text, e.guide_text, e.repo_key, e.repo_stars, e.spec_score,
                    e.payload_json
                 FROM skill_registry_entries e
                 WHERE (?1 IS NULL OR e.stage = ?1)
                   AND (?2 IS NULL OR e.category = ?2)
                 ORDER BY CASE WHEN ?3 THEN e.repo_stars END DESC,
                          CASE WHEN ?3 THEN e.name END, CASE WHEN ?3 THEN e.id END, e.rowid ASC",
            )
            .map_err(|error| format!("准备技能过滤查询失败: {error}"))?;

        let rows = statement
            .query_map(params![filter.stage, filter.category, popular], |row| {
                Ok(SkillRegistryCandidateRow {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    title_zh: row.get(2)?,
                    description: row.get(3)?,
                    stage: row.get(4)?,
                    category: row.get(5)?,
                    tags_text: row.get(6)?,
                    guide_text: row.get(7)?,
                    repo_key: row.get(8)?,
                    repo_stars: row.get(9)?,
                    spec_score: row.get(10)?,
                    payload_json: row.get(11)?,
                    bm25_raw: 0.0,
                })
            })
            .map_err(|error| format!("执行技能过滤查询失败: {error}"))?;

        for row in rows {
            let candidate = row.map_err(|error| format!("读取技能过滤结果失败: {error}"))?;
            if let Some(q) = substring.filter(|q| !q.is_empty()) {
                if ![
                    &candidate.name,
                    &candidate.title_zh,
                    &candidate.tags_text,
                    &candidate.description,
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(q))
                {
                    continue;
                }
            }
            if let Some(allowed) = filter.allowed_ids {
                if !allowed.contains(&candidate.id) {
                    continue;
                }
            }
            out.push(candidate);
            if out.len() >= limit {
                break;
            }
        }
    }

    Ok(out)
}
