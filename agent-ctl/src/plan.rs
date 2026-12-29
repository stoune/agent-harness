use crate::config::{HarnessConfig, ResolvedPlan};
use crate::git;
use crate::time_util;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub mod card_binding;

const CLAIM_REF_ROOT: &str = "refs/agent-ctl/claims";
const CLAIM_REF_V1: &str = "refs/agent-ctl/claims/v1/";
const LEGACY_CLAIMS_FILE: &str = "agent-claims.json";
const LEGACY_CLAIMS_LOCK: &str = "agent-claims.lock";
/// Written version. Version 1 has no agent name and stays readable.
const CLAIM_SCHEMA_VERSION: u32 = 2;
pub const AGENT_ENV: &str = "AGENT_CTL_AGENT";
const MAX_AGENT_CHARS: usize = 64;
const MAX_CLAIM_EXPIRY_EPOCH: i64 = 253_402_300_799;
static CLAIM_NONCE: AtomicU64 = AtomicU64::new(1);
static NEW_FILE_NONCE: AtomicU64 = AtomicU64::new(1);

pub const BEGIN_MARKER: &str = "<!-- BEGIN GENERATED TASKS -->";
pub const END_MARKER: &str = "<!-- END GENERATED TASKS -->";

pub const ALLOWED_STATUSES: &[&str] = &[
    "proposed",
    "ready",
    "in_progress",
    "blocked",
    "local_accepted",
    "done",
    "deferred",
];

pub const CLOSED_STATUSES: &[&str] = &["local_accepted", "done"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCard {
    pub id: String,
    pub plan: String,
    pub title: String,
    pub priority: String,
    pub status: String,
    pub depends_on: Vec<String>,
    pub updated: String,
    pub summary: String,
    pub workflow_binding: Option<card_binding::CardBinding>,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClaimEntry {
    pub worktree: String,
    /// `None` when the agent did not name itself. Never guessed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub host: String,
    pub live_status: String,
    pub claimed_at_utc: String,
    pub updated_at_utc: String,
    pub expires_at_utc: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub checks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ClaimRecord {
    version: u32,
    task_id: String,
    generation: String,
    revision: String,
    entry: ClaimEntry,
}

/// Read first, so that a newer version is named instead of its unknown fields.
#[derive(Deserialize)]
struct ClaimVersion {
    version: u32,
}

#[derive(Debug, Clone)]
struct ClaimSnapshot {
    oid: String,
    record: ClaimRecord,
}

#[derive(Debug, Clone)]
pub struct StatusOptions {
    pub plan: Option<String>,
    pub ready_only: bool,
}

#[derive(Debug, Clone)]
pub struct ClaimOptions {
    pub task_id: String,
    pub agent: Option<String>,
    pub status: String,
    pub ttl_minutes: i64,
    pub note: String,
    pub force: bool,
}

#[derive(Debug, Clone)]
pub struct ProgressOptions {
    pub task_id: String,
    pub agent: Option<String>,
    pub status: Option<String>,
    pub note: Option<String>,
    pub checks: Vec<String>,
    pub ttl_minutes: i64,
    pub force: bool,
}

#[derive(Debug, Clone)]
pub struct NewTaskOptions {
    pub title: String,
    pub id: Option<String>,
    pub plan: Option<String>,
    pub priority: String,
    pub status: String,
    pub depends_on: Vec<String>,
    pub summary: Option<String>,
    pub sync: bool,
}

fn priority_rank(priority: &str) -> Option<u8> {
    match priority {
        "P0" => Some(0),
        "P1" => Some(1),
        "P2" => Some(2),
        "P3" => Some(3),
        "independent" => Some(4),
        _ => None,
    }
}

fn status_rank(status: &str) -> u8 {
    match status {
        "in_progress" => 0,
        "ready" => 1,
        "proposed" => 2,
        "blocked" => 3,
        "local_accepted" => 4,
        "deferred" => 5,
        "done" => 6,
        _ => 99,
    }
}

pub fn is_allowed_status(status: &str) -> bool {
    ALLOWED_STATUSES.contains(&status)
}

pub fn is_dep_satisfied(dep_id: &str, by_id: &BTreeMap<String, TaskCard>) -> bool {
    match by_id.get(dep_id) {
        None => true,
        Some(card) => CLOSED_STATUSES.contains(&card.status.as_str()),
    }
}

#[derive(Debug, Default)]
pub(super) struct RawFrontmatter {
    pub(super) scalars: BTreeMap<String, String>,
    pub(super) lists: BTreeMap<String, Vec<String>>,
}

pub(super) fn parse_frontmatter_text(
    raw_text: &str,
    source_label: &str,
) -> Result<RawFrontmatter, String> {
    let normalized = raw_text.replace("\r\n", "\n");
    let text = normalized.strip_prefix('\u{feff}').unwrap_or(&normalized);
    if !text.starts_with("---\n") {
        return Err(format!("{source_label}: missing opening '---' frontmatter"));
    }
    let rest = &text[4..];
    let end_idx = if let Some(idx) = rest.find("\n---\n") {
        idx
    } else if let Some(stripped) = rest.strip_suffix("\n---") {
        stripped.len()
    } else {
        return Err(format!("{source_label}: missing closing '---' frontmatter"));
    };

    let header = &rest[..end_idx];
    let mut fm = RawFrontmatter::default();
    let mut seen_keys = BTreeSet::new();
    for raw_line in header.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k_raw, v_raw)) = line.split_once(':') else {
            return Err(format!(
                "{source_label}: invalid frontmatter line: {raw_line:?}"
            ));
        };
        let key = k_raw.trim().to_string();
        if key.is_empty() {
            return Err(format!("{source_label}: frontmatter key must not be empty"));
        }
        if !seen_keys.insert(key.clone()) {
            return Err(format!("{source_label}: duplicate frontmatter key {key:?}"));
        }
        let val = strip_inline_comment(v_raw.trim()).trim_end();
        if val.starts_with('[') && val.ends_with(']') {
            let inner = val[1..val.len() - 1].trim();
            let items = if inner.is_empty() {
                Vec::new()
            } else {
                inner
                    .split(',')
                    .map(|item| unquote(item.trim()).to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            };
            fm.lists.insert(key, items);
        } else {
            fm.scalars.insert(key, unquote(val).to_string());
        }
    }
    Ok(fm)
}

fn unquote(val: &str) -> &str {
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        &val[1..val.len() - 1]
    } else {
        val
    }
}

pub(super) fn strip_inline_comment(value: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    for (index, character) in value.char_indices() {
        if quote == Some('"') && escaped {
            escaped = false;
            continue;
        }
        if quote == Some('"') && character == '\\' {
            escaped = true;
            continue;
        }
        match (quote, character) {
            (Some(current), character) if current == character => quote = None,
            (None, '"' | '\'') => quote = Some(character),
            (None, '#')
                if index == 0
                    || value[..index]
                        .chars()
                        .next_back()
                        .is_some_and(char::is_whitespace) =>
            {
                return &value[..index];
            }
            _ => {}
        }
    }
    value
}

fn build_card(
    fm: RawFrontmatter,
    md_file: &Path,
    expected_plan: &str,
    seen_ids: &mut BTreeMap<String, PathBuf>,
) -> Result<TaskCard, String> {
    let workflow_binding = card_binding::parse_binding_fields(&fm, &md_file.display().to_string())?;
    let required = ["id", "title", "priority", "status", "updated", "summary"];
    let mut missing = Vec::new();
    for req in required {
        match fm.scalars.get(req) {
            Some(v) if !v.trim().is_empty() => {}
            _ => missing.push(req),
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "{}: missing required fields: {}",
            md_file.display(),
            missing.join(", ")
        ));
    }

    let id = fm.scalars["id"].trim().to_string();
    let stem = md_file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if stem != id {
        return Err(format!(
            "{}: filename stem {stem:?} must match id {id:?}",
            md_file.display()
        ));
    }

    let card_plan = match fm.scalars.get("plan") {
        Some(p) if !p.trim().is_empty() => {
            let trimmed = p.trim();
            if trimmed != expected_plan {
                return Err(format!(
                    "{}: plan {trimmed:?} does not match configured plan {expected_plan:?}",
                    md_file.display()
                ));
            }
            trimmed.to_string()
        }
        _ => expected_plan.to_string(),
    };

    let priority = fm.scalars["priority"].trim().to_string();
    if priority_rank(&priority).is_none() {
        return Err(format!(
            "{}: invalid priority {priority:?}; allowed: P0, P1, P2, P3, independent",
            md_file.display()
        ));
    }

    let status = fm.scalars["status"].trim().to_string();
    if !is_allowed_status(&status) {
        return Err(format!(
            "{}: invalid status {status:?}; allowed: {}",
            md_file.display(),
            ALLOWED_STATUSES.join(", ")
        ));
    }

    if fm.scalars.contains_key("depends_on") {
        return Err(format!(
            "{}: depends_on must be an inline list [...]",
            md_file.display()
        ));
    }
    let depends_on = fm.lists.get("depends_on").cloned().unwrap_or_default();

    if let Some(prev) = seen_ids.insert(id.clone(), md_file.to_path_buf()) {
        return Err(format!(
            "duplicate task id {id:?} in {} and {}",
            md_file.display(),
            prev.display()
        ));
    }

    Ok(TaskCard {
        id,
        plan: card_plan,
        title: fm.scalars["title"].trim().to_string(),
        priority,
        status,
        depends_on,
        updated: fm.scalars["updated"].trim().to_string(),
        summary: fm.scalars["summary"].trim().to_string(),
        workflow_binding,
        path: md_file.to_path_buf(),
    })
}

pub(crate) fn compare_cards(a: &TaskCard, b: &TaskCard) -> std::cmp::Ordering {
    let pa = priority_rank(&a.priority).unwrap_or(99);
    let pb = priority_rank(&b.priority).unwrap_or(99);
    pa.cmp(&pb)
        .then_with(|| status_rank(&a.status).cmp(&status_rank(&b.status)))
        .then_with(|| a.id.cmp(&b.id))
}

fn sort_cards(mut cards: Vec<TaskCard>) -> Vec<TaskCard> {
    cards.sort_by(compare_cards);
    cards
}

fn list_card_files(tasks_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut md_files: Vec<PathBuf> = fs::read_dir(tasks_dir)
        .map_err(|e| format!("failed to read {}: {e}", tasks_dir.display()))?
        .filter_map(|res| res.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("md"))
                && !p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("README.md"))
        })
        .collect();
    md_files.sort();
    Ok(md_files)
}

/// Returns the card together with the file text it was parsed from.
fn load_card_file(
    md_file: &Path,
    plan: &str,
    seen_ids: &mut BTreeMap<String, PathBuf>,
) -> Result<(TaskCard, String), String> {
    let text = fs::read_to_string(md_file)
        .map_err(|e| format!("failed to read {}: {e}", md_file.display()))?;
    let fm = parse_frontmatter_text(&text, &md_file.display().to_string())?;
    let card = build_card(fm, md_file, plan, seen_ids)?;
    Ok((card, text))
}

pub fn load_tasks_from_disk(plans: &[ResolvedPlan]) -> Result<Vec<TaskCard>, String> {
    let mut cards = Vec::new();
    let mut seen_ids = BTreeMap::new();
    for plan in plans {
        if !plan.tasks_dir.is_dir() {
            continue;
        }
        for md_file in list_card_files(&plan.tasks_dir)? {
            cards.push(load_card_file(&md_file, &plan.name, &mut seen_ids)?.0);
        }
    }
    Ok(sort_cards(cards))
}

/// A card file, or a tasks directory, that could not be loaded.
#[derive(Debug, Clone)]
pub(crate) struct CardLoadError {
    pub path: PathBuf,
    pub message: String,
}

/// Like `load_tasks_from_disk`, but one bad file does not hide the rest.
/// Each card comes with the text it was parsed from.
pub(crate) fn load_tasks_tolerant(
    plans: &[ResolvedPlan],
) -> (Vec<(TaskCard, String)>, Vec<CardLoadError>) {
    let mut cards = Vec::new();
    let mut errors = Vec::new();
    let mut seen_ids = BTreeMap::new();
    for plan in plans {
        if !plan.tasks_dir.is_dir() {
            continue;
        }
        let md_files = match list_card_files(&plan.tasks_dir) {
            Ok(files) => files,
            Err(message) => {
                errors.push(CardLoadError {
                    path: plan.tasks_dir.clone(),
                    message,
                });
                continue;
            }
        };
        for md_file in md_files {
            match load_card_file(&md_file, &plan.name, &mut seen_ids) {
                Ok(card) => cards.push(card),
                Err(message) => errors.push(CardLoadError {
                    path: md_file,
                    message,
                }),
            }
        }
    }
    (cards, errors)
}

pub fn load_archived_tasks(repo_root: &Path) -> Result<Vec<TaskCard>, String> {
    let archive_dir = repo_root.join("docs").join("archive").join("tasks");
    let entries = match fs::read_dir(&archive_dir) {
        Ok(entries) => entries,
        // Unix reports a file in the parent path as `NotADirectory`, Windows as `NotFound`.
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                || (error.kind() == std::io::ErrorKind::NotADirectory && !archive_dir.exists()) =>
        {
            let archive_parent = archive_dir
                .parent()
                .expect("archive directory has a parent");
            match fs::metadata(archive_parent) {
                Ok(metadata) if !metadata.is_dir() => {
                    return Err(format!(
                        "archive path {} is not a directory",
                        archive_parent.display()
                    ));
                }
                Err(parent_error) if parent_error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!(
                        "failed to inspect archive path {}: {parent_error}",
                        archive_parent.display()
                    ));
                }
                _ => {}
            }
            let docs_dir = archive_parent.parent().expect("archive path has a parent");
            match fs::metadata(docs_dir) {
                Ok(metadata) if !metadata.is_dir() => {
                    return Err(format!(
                        "archive path {} is not a directory",
                        docs_dir.display()
                    ));
                }
                Err(docs_error) if docs_error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!(
                        "failed to inspect archive path {}: {docs_error}",
                        docs_dir.display()
                    ));
                }
                _ => {}
            }
            return Ok(Vec::new());
        }
        Err(error) => {
            return Err(format!(
                "failed to read archive directory {}: {error}",
                archive_dir.display()
            ));
        }
    };

    let mut cards = Vec::new();
    let mut seen_ids = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "failed to read an entry in archive directory {}: {error}",
                archive_dir.display()
            )
        })?;
        let path = entry.path();
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
            || path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("README.md"))
        {
            continue;
        }

        let metadata = fs::metadata(&path).map_err(|error| {
            format!(
                "failed to inspect archived card {}: {error}",
                path.display()
            )
        })?;
        if !metadata.is_file() {
            continue;
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("failed to read archived card {}: {error}", path.display()))?;
        let fm = parse_frontmatter_text(&text, &path.display().to_string())?;
        let expected_plan = fm
            .scalars
            .get("plan")
            .map(|plan| plan.trim().to_string())
            .filter(|plan| !plan.is_empty())
            .unwrap_or_default();
        let card = build_card(fm, &path, &expected_plan, &mut seen_ids)?;
        cards.push(card);
    }

    Ok(sort_cards(cards))
}

fn load_archived_task_ids(repo_root: &Path) -> Result<BTreeSet<String>, String> {
    Ok(load_archived_tasks(repo_root)?
        .into_iter()
        .map(|card| card.id)
        .collect())
}

fn load_tasks_from_git_index(
    repo_root: &Path,
    plans: &[ResolvedPlan],
) -> Result<Vec<TaskCard>, String> {
    let mut cards = Vec::new();
    let mut seen_ids = BTreeMap::new();
    for plan in plans {
        let rel_dir = git::to_repo_posix(repo_root, &plan.tasks_dir)?;
        let listed = git::run_git(repo_root, &["ls-files", "--", &rel_dir])?;
        let mut rel_paths: Vec<String> = listed
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        rel_paths.sort();
        for rel_clean in rel_paths {
            let lower = rel_clean.to_ascii_lowercase();
            if !lower.ends_with(".md") || lower.ends_with("/readme.md") || lower == "readme.md" {
                continue;
            }
            let spec = format!(":{rel_clean}");
            let blob_text = git::run_git(repo_root, &["show", &spec])?;
            let md_file = repo_root.join(rel_clean.replace('/', std::path::MAIN_SEPARATOR_STR));
            let fm = parse_frontmatter_text(&blob_text, &spec)?;
            cards.push(build_card(fm, &md_file, &plan.name, &mut seen_ids)?);
        }
    }
    Ok(sort_cards(cards))
}

pub fn render_plan_table(plan: &ResolvedPlan, cards: &[TaskCard]) -> String {
    let index_dir = plan.index.parent().unwrap_or_else(|| Path::new("."));
    let mut lines = vec![
        "| ID | Priority | Status | Depends On | Summary |".to_string(),
        "|---|---|---|---|---|".to_string(),
    ];
    for card in cards {
        if card.plan != plan.name {
            continue;
        }
        let rel_link = git::relative_posix_link(index_dir, &card.path);
        let deps = if card.depends_on.is_empty() {
            "—".to_string()
        } else {
            card.depends_on
                .iter()
                .map(|d| format!("`{d}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let title_esc = card.title.replace('|', "\\|");
        let summary_esc = card.summary.replace('|', "\\|");
        lines.push(format!(
            "| [`{}`]({rel_link}) | `{}` | `{}` ({}) | {deps} | **{title_esc}** — {summary_esc} |",
            card.id, card.priority, card.status, card.updated
        ));
    }
    lines.join("\n")
}

pub fn sync_or_validate(
    repo_root: &Path,
    config: &HarnessConfig,
    check_only: bool,
    cards_only: bool,
    from_index: bool,
) -> i32 {
    let plans = config.resolved_plans(repo_root);
    if plans.is_empty() {
        if check_only || cards_only {
            println!("Sharded roadmap disabled in .github/harness.toml (OK).");
        }
        return 0;
    }

    let all_cards = if from_index {
        load_tasks_from_git_index(repo_root, &plans)
    } else {
        load_tasks_from_disk(&plans)
    };
    let all_cards = match all_cards {
        Ok(c) => c,
        Err(err) => {
            eprintln!("ERROR: {err}");
            return 1;
        }
    };

    let mut staged_paths = BTreeSet::new();
    if from_index {
        match git::run_git(repo_root, &["diff", "--cached", "--name-only"]) {
            Ok(out) => {
                for line in out.lines() {
                    let clean = line.trim().replace('\\', "/");
                    if !clean.is_empty() {
                        staged_paths.insert(clean);
                    }
                }
            }
            Err(err) => {
                eprintln!("ERROR: {err}");
                return 1;
            }
        }
    }

    let mut errors = Vec::new();
    let budget = config.project.index_budget_bytes;

    for plan in &plans {
        let rel_index = match git::to_repo_posix(repo_root, &plan.index) {
            Ok(r) => r,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        let rel_tasks_prefix = match git::to_repo_posix(repo_root, &plan.tasks_dir) {
            Ok(r) => format!("{r}/"),
            Err(e) => {
                errors.push(e);
                continue;
            }
        };

        if from_index
            && !staged_paths
                .iter()
                .any(|p| p == &rel_index || p.starts_with(&rel_tasks_prefix))
        {
            continue;
        }

        if !plan.index.is_file() {
            errors.push(format!("Missing index file: {}", plan.index.display()));
            continue;
        }

        let raw_content = if from_index {
            let spec = format!(":{rel_index}");
            git::run_git(repo_root, &["show", &spec])
                .or_else(|_| {
                    fs::read_to_string(&plan.index).map_err(|e| format!("read error: {e}"))
                })
                .map(|s| s.replace("\r\n", "\n"))
        } else {
            fs::read_to_string(&plan.index)
                .map(|s| s.replace("\r\n", "\n"))
                .map_err(|e| format!("failed to read {}: {e}", plan.index.display()))
        };

        let content = match raw_content {
            Ok(c) => c,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };

        let Some((before, rest)) = content.split_once(BEGIN_MARKER) else {
            errors.push(format!(
                "{}: missing {BEGIN_MARKER:?} / {END_MARKER:?} markers",
                plan.index.display()
            ));
            continue;
        };
        let Some((_, after)) = rest.split_once(END_MARKER) else {
            errors.push(format!(
                "{}: missing {BEGIN_MARKER:?} / {END_MARKER:?} markers",
                plan.index.display()
            ));
            continue;
        };

        let generated = render_plan_table(plan, &all_cards);
        let updated = format!("{before}{BEGIN_MARKER}\n{generated}\n{END_MARKER}{after}");

        if updated.len() > budget {
            errors.push(format!(
                "{}: size {} B exceeds {} B budget; move prose to task cards or archive",
                plan.index.display(),
                updated.len(),
                budget
            ));
            continue;
        }

        if cards_only {
            continue;
        }

        if check_only {
            if updated != content {
                errors.push(format!(
                    "{}: table out of sync (run: agent-ctl plan sync)",
                    plan.index.display()
                ));
            }
        } else if updated != content {
            if from_index && git::has_unstaged_changes(repo_root, &rel_index) {
                let mode = git::staged_file_mode(repo_root, &rel_index)
                    .unwrap_or_else(|| "100644".to_string());
                if let Err(e) =
                    git::update_index_blob(repo_root, &mode, &rel_index, updated.as_bytes())
                {
                    errors.push(e);
                    continue;
                }
                if let Ok(wt_raw) = fs::read_to_string(&plan.index) {
                    let wt_norm = wt_raw.replace("\r\n", "\n");
                    if let Some((wt_before, wt_rest)) = wt_norm.split_once(BEGIN_MARKER) {
                        if let Some((_, wt_after)) = wt_rest.split_once(END_MARKER) {
                            let wt_updated = format!(
                                "{wt_before}{BEGIN_MARKER}\n{generated}\n{END_MARKER}{wt_after}"
                            );
                            let _ = write_lf_atomic(&plan.index, &wt_updated);
                        }
                    }
                }
            } else {
                if let Err(e) = write_lf_atomic(&plan.index, &updated) {
                    errors.push(e);
                    continue;
                }
                if from_index {
                    if let Err(e) = git::run_git(repo_root, &["add", "--", &rel_index]) {
                        errors.push(e);
                        continue;
                    }
                }
            }
            println!("Updated {rel_index}");
        }
    }

    if !errors.is_empty() {
        for err in errors {
            eprintln!("ERROR: {err}");
        }
        return 1;
    }

    if check_only || cards_only {
        let label = if cards_only {
            format!("Task cards & {} B budget", budget)
        } else {
            "Roadmap indexes".to_string()
        };
        println!("{label} OK ({} task cards verified).", all_cards.len());
    }
    0
}

fn claim_ref(task_id: &str) -> Result<String, String> {
    if task_id.is_empty() {
        return Err("task ID must not be empty".to_string());
    }
    let encoded = task_id
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let reference = format!("{CLAIM_REF_V1}{encoded}");
    if reference.len() > 900 {
        return Err("task ID is too long for a Git claim ref".to_string());
    }
    Ok(reference)
}

fn task_id_from_ref(reference: &str) -> Result<String, String> {
    if reference == CLAIM_REF_ROOT {
        return Err(format!("unexpected direct claim ref {reference}"));
    }
    let Some(suffix) = reference.strip_prefix(CLAIM_REF_V1) else {
        return Err(format!(
            "unsupported or malformed claim ref {reference}; supported namespace is {CLAIM_REF_V1}<hex-task-id>"
        ));
    };
    if suffix.is_empty() || suffix.len() % 2 != 0 {
        return Err(format!("malformed task ID in claim ref {reference}"));
    }
    let mut bytes = Vec::with_capacity(suffix.len() / 2);
    for pair in suffix.as_bytes().chunks_exact(2) {
        let hex = std::str::from_utf8(pair)
            .map_err(|_| format!("malformed task ID in claim ref {reference}"))?;
        bytes.push(
            u8::from_str_radix(hex, 16)
                .map_err(|_| format!("malformed task ID in claim ref {reference}"))?,
        );
    }
    let task_id = String::from_utf8(bytes)
        .map_err(|_| format!("task ID in claim ref {reference} is not valid UTF-8"))?;
    if claim_ref(&task_id)? != reference {
        return Err(format!(
            "non-canonical task ID encoding in claim ref {reference}"
        ));
    }
    Ok(task_id)
}

fn ensure_legacy_claims_absent(repo_root: &Path) -> Result<(), String> {
    let common_dir = git::git_common_dir(repo_root)?;
    for filename in [LEGACY_CLAIMS_FILE, LEGACY_CLAIMS_LOCK] {
        let path = common_dir.join(filename);
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(format!(
                    "legacy claims state exists at {}; stop all old agent-ctl writers, back it up, and remove it before using Git-ref claims. Old binaries do not read Git refs and can create split-brain state.",
                    path.display()
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "cannot inspect legacy claims state {}: {error}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}

/// Trims an agent name. An empty name means that the agent is unknown.
fn normalize_agent(name: &str) -> Result<Option<String>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if name.chars().count() > MAX_AGENT_CHARS || name.chars().any(char::is_control) {
        return Err(format!(
            "invalid agent name {name:?}; use at most {MAX_AGENT_CHARS} printable characters"
        ));
    }
    Ok(Some(name.to_string()))
}

/// Agent name from `--agent`, otherwise from the environment.
fn requested_agent(option: Option<&str>) -> Result<Option<String>, String> {
    match option {
        Some(name) => normalize_agent(name)?
            .map(Some)
            .ok_or_else(|| "`--agent` requires a non-empty name".to_string()),
        None => normalize_agent(&std::env::var(AGENT_ENV).unwrap_or_default())
            .map_err(|error| format!("{AGENT_ENV}: {error}")),
    }
}

pub fn agent_label(agent: Option<&str>) -> &str {
    agent.unwrap_or("unknown")
}

fn validate_claim_record(record: &ClaimRecord, expected_task_id: &str) -> Result<(), String> {
    if record.version == 1 && record.entry.agent.is_some() {
        return Err(format!(
            "claim for {expected_task_id} has an agent name, which schema version 1 does not allow"
        ));
    }
    if let Some(agent) = &record.entry.agent {
        if normalize_agent(agent)?.as_deref() != Some(agent) {
            return Err(format!(
                "claim for {expected_task_id} has an invalid agent name {agent:?}"
            ));
        }
    }
    if record.task_id != expected_task_id {
        return Err(format!(
            "claim ref task ID {expected_task_id} does not match payload task ID {}",
            record.task_id
        ));
    }
    if record.generation.is_empty() || record.revision.is_empty() {
        return Err(format!(
            "claim for {expected_task_id} has an empty generation or revision"
        ));
    }
    if record.entry.worktree.is_empty() || record.entry.host.is_empty() {
        return Err(format!(
            "claim for {expected_task_id} has an empty owner or host"
        ));
    }
    if !is_allowed_status(&record.entry.live_status) {
        return Err(format!(
            "claim for {expected_task_id} has unknown status {:?}",
            record.entry.live_status
        ));
    }
    for value in [
        &record.entry.claimed_at_utc,
        &record.entry.updated_at_utc,
        &record.entry.expires_at_utc,
    ] {
        if time_util::parse_iso_utc_epoch(value).is_none() {
            return Err(format!(
                "claim for {expected_task_id} has an invalid timestamp {value:?}"
            ));
        }
    }
    Ok(())
}

fn load_claim_records(repo_root: &Path) -> Result<BTreeMap<String, ClaimSnapshot>, String> {
    let mut claims = BTreeMap::new();
    for (reference, oid) in list_claim_refs(repo_root)? {
        let task_id = task_id_from_ref(&reference)?;
        let snapshot = read_claim_record(repo_root, &task_id, &oid)?;
        if claims.insert(task_id.clone(), snapshot).is_some() {
            return Err(format!("duplicate Git claim refs for task {task_id}"));
        }
    }
    Ok(claims)
}

/// Reference name and object ID of every claim.
fn list_claim_refs(repo_root: &Path) -> Result<Vec<(String, String)>, String> {
    ensure_legacy_claims_absent(repo_root)?;
    let refs = git::run_git(
        repo_root,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(objectname)",
            CLAIM_REF_ROOT,
        ],
    )?;
    refs.lines()
        .map(|line| {
            line.split_once('\0')
                .map(|(reference, oid)| (reference.to_string(), oid.to_string()))
                .ok_or_else(|| format!("malformed output while listing claim refs: {line:?}"))
        })
        .collect()
}

fn read_claim_record(repo_root: &Path, task_id: &str, oid: &str) -> Result<ClaimSnapshot, String> {
    let bytes = git::run_git_bytes(repo_root, &["cat-file", "blob", oid])?;
    if bytes.len() > 64 * 1024 {
        return Err(format!("claim for {task_id} exceeds the 64 KiB size limit"));
    }
    let invalid = |error| format!("claim for {task_id} has invalid or incompatible JSON: {error}");
    let ClaimVersion { version } = serde_json::from_slice(&bytes).map_err(invalid)?;
    if !(1..=CLAIM_SCHEMA_VERSION).contains(&version) {
        return Err(format!(
            "claim for {task_id} uses unsupported schema version {version}; this agent-ctl reads versions 1 to {CLAIM_SCHEMA_VERSION}"
        ));
    }
    let record: ClaimRecord = serde_json::from_slice(&bytes).map_err(invalid)?;
    validate_claim_record(&record, task_id)?;
    Ok(ClaimSnapshot {
        oid: oid.to_string(),
        record,
    })
}

fn active_claims(
    claims: BTreeMap<String, ClaimSnapshot>,
    now: i64,
) -> BTreeMap<String, ClaimEntry> {
    claims
        .into_iter()
        .filter_map(|(task_id, snapshot)| {
            let expiry = time_util::parse_iso_utc_epoch(&snapshot.record.entry.expires_at_utc)?;
            (expiry > now).then_some((task_id, snapshot.record.entry))
        })
        .collect()
}

pub fn load_active_claims(repo_root: &Path) -> Result<BTreeMap<String, ClaimEntry>, String> {
    Ok(active_claims(
        load_claim_records(repo_root)?,
        time_util::now_epoch_secs(),
    ))
}

/// A claim ref that could not be read. `task_id` is known when the name is valid.
#[derive(Debug, Clone)]
pub(crate) struct ClaimLoadError {
    pub reference: String,
    pub task_id: Option<String>,
    pub message: String,
}

/// All claim entries, including expired ones. One bad ref does not hide the rest.
pub(crate) fn load_claims_tolerant(
    repo_root: &Path,
) -> Result<(BTreeMap<String, ClaimEntry>, Vec<ClaimLoadError>), String> {
    let mut claims = BTreeMap::new();
    let mut errors = Vec::new();
    for (reference, oid) in list_claim_refs(repo_root)? {
        let task_id = match task_id_from_ref(&reference) {
            Ok(task_id) => task_id,
            Err(message) => {
                errors.push(ClaimLoadError {
                    reference,
                    task_id: None,
                    message,
                });
                continue;
            }
        };
        match read_claim_record(repo_root, &task_id, &oid) {
            Ok(snapshot) => {
                if claims
                    .insert(task_id.clone(), snapshot.record.entry)
                    .is_some()
                {
                    // Neither ref can be trusted, so report the task as unreadable.
                    claims.remove(&task_id);
                    errors.push(ClaimLoadError {
                        reference,
                        message: format!("duplicate Git claim refs for task {task_id}"),
                        task_id: Some(task_id),
                    });
                }
            }
            Err(message) => errors.push(ClaimLoadError {
                reference,
                task_id: Some(task_id),
                message,
            }),
        }
    }
    Ok((claims, errors))
}

fn next_claim_nonce() -> Result<String, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("system clock is before UNIX epoch: {error}"))?
        .as_nanos();
    let counter = CLAIM_NONCE.fetch_add(1, Ordering::Relaxed);
    Ok(format!("{nanos:x}-{:x}-{counter:x}", std::process::id()))
}

fn save_claim_record(
    repo_root: &Path,
    reference: &str,
    record: &ClaimRecord,
    expected_oid: Option<&str>,
) -> Result<(), String> {
    ensure_legacy_claims_absent(repo_root)?;
    let bytes = serde_json::to_vec(record).map_err(|error| format!("claim JSON error: {error}"))?;
    if bytes.len() > 64 * 1024 {
        return Err("claim exceeds the 64 KiB size limit".to_string());
    }
    let oid = git::run_git_with_stdin(repo_root, &["hash-object", "-w", "--stdin"], &bytes)
        .map_err(|error| git::common_dir_write_error(repo_root).unwrap_or(error))?;
    let oid = oid.trim();
    if oid.is_empty() {
        return Err("git hash-object returned an empty object ID for a claim".to_string());
    }
    ensure_legacy_claims_absent(repo_root)?;
    let update = match expected_oid {
        Some(old_oid) => format!("update {reference} {oid} {old_oid}\n"),
        None => format!("create {reference} {oid}\n"),
    };
    git::run_git_with_stdin(repo_root, &["update-ref", "--stdin"], update.as_bytes()).map_err(
        |error| {
            git::common_dir_write_error(repo_root).unwrap_or_else(|| {
                format!("claim changed concurrently or Git update failed: {error}")
            })
        },
    )?;
    ensure_legacy_claims_absent(repo_root).map_err(|error| {
        format!("claim ref was updated, but legacy state appeared concurrently: {error}")
    })
}

fn delete_claim_ref(repo_root: &Path, reference: &str, expected_oid: &str) -> Result<(), String> {
    ensure_legacy_claims_absent(repo_root)?;
    let delete = format!("delete {reference} {expected_oid}\n");
    git::run_git_with_stdin(repo_root, &["update-ref", "--stdin"], delete.as_bytes()).map_err(
        |error| {
            git::common_dir_write_error(repo_root).unwrap_or_else(|| {
                format!("claim changed concurrently or Git delete failed: {error}")
            })
        },
    )?;
    ensure_legacy_claims_absent(repo_root).map_err(|error| {
        format!("claim ref was deleted, but legacy state appeared concurrently: {error}")
    })
}

fn claim_expiry(now: i64, ttl_minutes: i64) -> Result<i64, String> {
    let expiry = now
        .checked_add(
            ttl_minutes
                .max(1)
                .checked_mul(60)
                .ok_or_else(|| "claim TTL is too large".to_string())?,
        )
        .ok_or_else(|| "claim expiry is outside the supported timestamp range".to_string())?;
    if expiry > MAX_CLAIM_EXPIRY_EPOCH {
        return Err("claim expiry is outside the supported timestamp range".to_string());
    }
    Ok(expiry)
}

#[derive(Debug)]
enum ExclusiveWriteError {
    AlreadyExists,
    Failed(String),
}

fn cleanup_temp_file(temp: &Path) -> Result<(), String> {
    fs::remove_file(temp).map_err(|error| {
        format!(
            "failed to remove temporary file {}: {error}",
            temp.display()
        )
    })
}

fn write_lf_new_atomic(
    target: &Path,
    content: &str,
) -> Result<Option<String>, ExclusiveWriteError> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("task-card");
    let (temp, mut file) = (0..100)
        .find_map(|_| {
            let nonce = NEW_FILE_NONCE.fetch_add(1, Ordering::Relaxed);
            let temp = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
            {
                Ok(file) => Some(Ok((temp, file))),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(ExclusiveWriteError::Failed(format!(
                    "failed to create temporary file {}: {error}",
                    temp.display()
                )))),
            }
        })
        .unwrap_or_else(|| {
            Err(ExclusiveWriteError::Failed(
                "failed to allocate a unique temporary file name".to_string(),
            ))
        })?;

    if let Err(error) = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        let cleanup = cleanup_temp_file(&temp).err();
        let detail = cleanup
            .map(|cleanup| format!("{error}; {cleanup}"))
            .unwrap_or_else(|| error.to_string());
        return Err(ExclusiveWriteError::Failed(format!(
            "failed to write temporary file {}: {detail}",
            temp.display()
        )));
    }
    drop(file);

    match fs::hard_link(&temp, target) {
        Ok(()) => match cleanup_temp_file(&temp) {
            Ok(()) => Ok(None),
            Err(error) => Ok(Some(format!("created {} but {error}", target.display()))),
        },
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            match cleanup_temp_file(&temp) {
                Ok(()) => Err(ExclusiveWriteError::AlreadyExists),
                Err(cleanup) => Err(ExclusiveWriteError::Failed(format!(
                    "task card already exists at {}; {cleanup}",
                    target.display()
                ))),
            }
        }
        Err(error) => {
            let cleanup = cleanup_temp_file(&temp).err();
            let detail = cleanup
                .map(|cleanup| format!("{error}; {cleanup}"))
                .unwrap_or_else(|| error.to_string());
            Err(ExclusiveWriteError::Failed(format!(
                "failed to publish {}: {detail}",
                target.display()
            )))
        }
    }
}

pub fn write_lf_atomic(target: &Path, content: &str) -> Result<(), String> {
    let existing_perms = fs::symlink_metadata(target)
        .ok()
        .filter(|m| !m.file_type().is_symlink())
        .map(|m| m.permissions());
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("target");
    let tmp = target.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&tmp, content.as_bytes())
        .map_err(|e| format!("failed to write {}: {e}", tmp.display()))?;
    if let Some(perms) = existing_perms {
        let _ = fs::set_permissions(&tmp, perms);
    }
    if let Err(e) = fs::rename(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "failed to replace {} with temp file: {e}",
            target.display()
        ));
    }
    Ok(())
}

fn worktree_owner_string(repo_root: &Path) -> String {
    git::clean_path(repo_root).to_string_lossy().into_owned()
}

fn local_hostname() -> String {
    env::var("COMPUTERNAME")
        .or_else(|_| env::var("HOSTNAME"))
        .unwrap_or_else(|_| "localhost".to_string())
}

pub fn cmd_status(repo_root: &Path, config: &HarnessConfig, opts: &StatusOptions) -> i32 {
    let plans = config.resolved_plans(repo_root);
    if let Some(filter) = &opts.plan {
        if !plans.iter().any(|p| &p.name == filter) {
            let valid: Vec<_> = plans.iter().map(|p| p.name.as_str()).collect();
            eprintln!(
                "ERROR: unknown plan {:?}; configured plans: {}",
                filter,
                valid.join(", ")
            );
            return 1;
        }
    }

    let all_cards = match load_tasks_from_disk(&plans) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };
    let by_id: BTreeMap<String, TaskCard> = all_cards
        .iter()
        .map(|c| (c.id.clone(), c.clone()))
        .collect();
    let claim_records = match load_claim_records(repo_root) {
        Ok(claims) => claims,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let now = time_util::now_epoch_secs();
    let claims = active_claims(claim_records.clone(), now);

    if !claim_records.is_empty() {
        println!("=== Git-ref parallel session state ===");
        for (tid, snapshot) in &claim_records {
            let info = &snapshot.record.entry;
            let active = time_util::parse_iso_utc_epoch(&info.expires_at_utc)
                .is_some_and(|expiry| expiry > now);
            let state = if active {
                format!("CLAIMED:{}", info.live_status)
            } else {
                "EXPIRED".to_string()
            };
            let chk_str = if info.checks.is_empty() {
                String::new()
            } else {
                format!(" | checks={}", info.checks.len())
            };
            println!(
                "  [{state}] {tid}: agent={} | worktree={} | expires={}{chk_str} | note={}",
                agent_label(info.agent.as_deref()),
                info.worktree,
                info.expires_at_utc,
                info.note
            );
            let tail_start = info.checks.len().saturating_sub(3);
            for chk in &info.checks[tail_start..] {
                println!("    -> check: {chk}");
            }
        }
        println!();
    }

    for card in &all_cards {
        if let Some(plan_filter) = &opts.plan {
            if &card.plan != plan_filter {
                continue;
            }
        }
        if opts.ready_only {
            let ready_state = matches!(card.status.as_str(), "ready" | "in_progress" | "proposed");
            let deps_ok = card.depends_on.iter().all(|d| is_dep_satisfied(d, &by_id));
            if !ready_state || !deps_ok || claims.contains_key(&card.id) {
                continue;
            }
        }

        let claim_info = claims.get(&card.id);
        let eff_status = claim_info
            .map(|c| c.live_status.as_str())
            .unwrap_or(&card.status);
        let claim_tag = if claim_info.is_some() {
            " [CLAIMED]"
        } else {
            ""
        };
        let unmet: Vec<&str> = card
            .depends_on
            .iter()
            .filter(|d| !is_dep_satisfied(d, &by_id))
            .map(String::as_str)
            .collect();
        let dep_tag = if unmet.is_empty() {
            String::new()
        } else {
            format!(" (waiting on: {})", unmet.join(", "))
        };
        println!(
            "{:<24} | {:<14} | {:<11} | {:<14}{claim_tag}{dep_tag} | {}",
            card.id, card.plan, card.priority, eff_status, card.title
        );
    }
    0
}

pub fn cmd_claim(repo_root: &Path, config: &HarnessConfig, opts: &ClaimOptions) -> i32 {
    if !is_allowed_status(&opts.status) {
        eprintln!(
            "ERROR: invalid status {:?}; allowed: {}",
            opts.status,
            ALLOWED_STATUSES.join(", ")
        );
        return 1;
    }
    let agent = match requested_agent(opts.agent.as_deref()) {
        Ok(agent) => agent,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let plans = config.resolved_plans(repo_root);
    if !plans.is_empty() && !opts.force {
        match load_tasks_from_disk(&plans) {
            Ok(cards) => {
                if !cards.iter().any(|c| c.id == opts.task_id) {
                    eprintln!(
                        "ERROR: unknown task ID {:?}. Pass --force for an ad-hoc slice ID.",
                        opts.task_id
                    );
                    return 1;
                }
            }
            Err(e) => {
                eprintln!("ERROR: {e}");
                return 1;
            }
        }
    }

    let claims = match load_claim_records(repo_root) {
        Ok(claims) => claims,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let reference = match claim_ref(&opts.task_id) {
        Ok(reference) => reference,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let wt = worktree_owner_string(repo_root);
    let now = time_util::now_epoch_secs();
    let expiry = match claim_expiry(now, opts.ttl_minutes) {
        Ok(expiry) => expiry,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let existing = claims.get(&opts.task_id);
    let existing_active = existing.is_some_and(|snapshot| {
        time_util::parse_iso_utc_epoch(&snapshot.record.entry.expires_at_utc)
            .is_some_and(|expires| expires > now)
    });
    if let Some(existing) = existing.filter(|_| existing_active) {
        if !paths_equal_platform(&existing.record.entry.worktree, &wt) && !opts.force {
            eprintln!(
                "ERROR: {} is already claimed by agent {} in {} until {} ({}).",
                opts.task_id,
                agent_label(existing.record.entry.agent.as_deref()),
                existing.record.entry.worktree,
                existing.record.entry.expires_at_utc,
                existing.record.entry.note
            );
            return 2;
        }
    }

    let now_iso = time_util::format_utc_iso(now);
    let exp_iso = time_util::format_utc_iso(expiry);
    let retain_owner_state = existing_active
        && existing
            .is_some_and(|snapshot| paths_equal_platform(&snapshot.record.entry.worktree, &wt));
    let generation = if retain_owner_state {
        existing
            .map(|snapshot| snapshot.record.generation.clone())
            .unwrap_or_default()
    } else {
        match next_claim_nonce() {
            Ok(generation) => generation,
            Err(error) => {
                eprintln!("ERROR: {error}");
                return 1;
            }
        }
    };
    let record = ClaimRecord {
        version: CLAIM_SCHEMA_VERSION,
        task_id: opts.task_id.clone(),
        generation,
        revision: match next_claim_nonce() {
            Ok(revision) => revision,
            Err(error) => {
                eprintln!("ERROR: {error}");
                return 1;
            }
        },
        entry: ClaimEntry {
            worktree: wt.clone(),
            agent: agent.clone(),
            host: local_hostname(),
            live_status: opts.status.clone(),
            claimed_at_utc: if retain_owner_state {
                existing
                    .map(|snapshot| snapshot.record.entry.claimed_at_utc.clone())
                    .unwrap_or_else(|| now_iso.clone())
            } else {
                now_iso.clone()
            },
            updated_at_utc: now_iso,
            expires_at_utc: exp_iso.clone(),
            note: opts.note.clone(),
            checks: if retain_owner_state {
                existing
                    .map(|snapshot| snapshot.record.entry.checks.clone())
                    .unwrap_or_default()
            } else {
                Vec::new()
            },
        },
    };

    if let Err(error) = save_claim_record(
        repo_root,
        &reference,
        &record,
        existing.map(|snapshot| snapshot.oid.as_str()),
    ) {
        eprintln!("ERROR: {error}");
        return 1;
    }
    println!(
        "Claimed {} ({}) for agent {} in {} until {}.",
        opts.task_id,
        opts.status,
        agent_label(agent.as_deref()),
        wt,
        exp_iso
    );
    0
}

pub fn cmd_progress(repo_root: &Path, opts: &ProgressOptions) -> i32 {
    if let Some(st) = &opts.status {
        if !is_allowed_status(st) {
            eprintln!(
                "ERROR: invalid status {:?}; allowed: {}",
                st,
                ALLOWED_STATUSES.join(", ")
            );
            return 1;
        }
    }
    let agent = match requested_agent(opts.agent.as_deref()) {
        Ok(agent) => agent,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };

    let claims = match load_claim_records(repo_root) {
        Ok(claims) => claims,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let Some(existing) = claims.get(&opts.task_id) else {
        eprintln!(
            "ERROR: {} has no claim; run `agent-ctl plan claim` before recording progress.",
            opts.task_id
        );
        return 2;
    };
    let reference = match claim_ref(&opts.task_id) {
        Ok(reference) => reference,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let wt = worktree_owner_string(repo_root);
    let now = time_util::now_epoch_secs();
    let existing_expiry = time_util::parse_iso_utc_epoch(&existing.record.entry.expires_at_utc)
        .ok_or_else(|| format!("claim for {} has an invalid expiry", opts.task_id));
    let existing_expiry = match existing_expiry {
        Ok(expiry) => expiry,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let owner_matches = paths_equal_platform(&existing.record.entry.worktree, &wt);
    if existing_expiry <= now {
        eprintln!(
            "ERROR: claim for {} has expired; reclaim it with `agent-ctl plan claim` before recording progress.",
            opts.task_id
        );
        return 2;
    }
    if !owner_matches && !opts.force {
        eprintln!(
            "ERROR: {} is claimed by agent {} in another worktree ({}).",
            opts.task_id,
            agent_label(existing.record.entry.agent.as_deref()),
            existing.record.entry.worktree
        );
        return 2;
    }

    let now_iso = time_util::format_utc_iso(now);
    let new_expiry = match claim_expiry(now, opts.ttl_minutes) {
        Ok(expiry) => expiry,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let takeover = !owner_matches;
    let mut entry = existing.record.entry.clone();
    if takeover {
        entry.worktree = wt;
        entry.agent = None;
        entry.host = local_hostname();
        entry.claimed_at_utc = now_iso.clone();
        entry.note.clear();
        entry.checks.clear();
    }
    // Without a name, progress in the same worktree keeps the recorded agent.
    if agent.is_some() {
        entry.agent = agent;
    }
    if let Some(status) = &opts.status {
        entry.live_status = status.clone();
    }
    if let Some(note) = &opts.note {
        entry.note = note.clone();
    }
    entry.checks.extend(opts.checks.iter().cloned());
    if entry.checks.len() > 20 {
        let drop_count = entry.checks.len() - 20;
        entry.checks.drain(0..drop_count);
    }
    entry.updated_at_utc = now_iso;
    entry.expires_at_utc = time_util::format_utc_iso(new_expiry);
    let generation = if takeover {
        match next_claim_nonce() {
            Ok(generation) => generation,
            Err(error) => {
                eprintln!("ERROR: {error}");
                return 1;
            }
        }
    } else {
        existing.record.generation.clone()
    };
    let record = ClaimRecord {
        version: CLAIM_SCHEMA_VERSION,
        task_id: opts.task_id.clone(),
        generation,
        revision: match next_claim_nonce() {
            Ok(revision) => revision,
            Err(error) => {
                eprintln!("ERROR: {error}");
                return 1;
            }
        },
        entry,
    };
    let live = record.entry.live_status.clone();
    if let Err(error) = save_claim_record(repo_root, &reference, &record, Some(&existing.oid)) {
        eprintln!("ERROR: {error}");
        return 1;
    }
    println!(
        "Updated live progress for {} (status={live}).",
        opts.task_id
    );
    0
}

pub fn cmd_release(repo_root: &Path, task_id: &str, force: bool) -> i32 {
    let claims = match load_claim_records(repo_root) {
        Ok(claims) => claims,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    let Some(existing) = claims.get(task_id) else {
        println!("{task_id} had no active claim.");
        return 0;
    };
    let wt = worktree_owner_string(repo_root);
    let is_active = time_util::parse_iso_utc_epoch(&existing.record.entry.expires_at_utc)
        .is_some_and(|expiry| expiry > time_util::now_epoch_secs());
    if is_active && !paths_equal_platform(&existing.record.entry.worktree, &wt) && !force {
        eprintln!(
            "ERROR: {task_id} is claimed by agent {} in another worktree ({}). Pass --force to override.",
            agent_label(existing.record.entry.agent.as_deref()),
            existing.record.entry.worktree
        );
        return 2;
    }
    let reference = match claim_ref(task_id) {
        Ok(reference) => reference,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };
    if let Err(error) = delete_claim_ref(repo_root, &reference, &existing.oid) {
        eprintln!("ERROR: {error}");
        return 1;
    }
    println!("Released {task_id}.");
    0
}

pub fn cmd_new_task(repo_root: &Path, config: &HarnessConfig, opts: &NewTaskOptions) -> i32 {
    let plans = config.resolved_plans(repo_root);
    if plans.is_empty() {
        eprintln!("ERROR: sharded roadmap is disabled in .github/harness.toml.");
        return 1;
    }

    let target_plan = match &opts.plan {
        Some(name) => match plans.iter().find(|p| &p.name == name) {
            Some(p) => p,
            None => {
                let valid: Vec<_> = plans.iter().map(|p| p.name.as_str()).collect();
                eprintln!(
                    "ERROR: unknown plan {:?}; configured plans: {}",
                    name,
                    valid.join(", ")
                );
                return 1;
            }
        },
        None => {
            if plans.len() > 1 {
                let valid: Vec<_> = plans.iter().map(|p| p.name.as_str()).collect();
                eprintln!(
                    "ERROR: multiple plans configured ({}); specify `--plan <NAME>`.",
                    valid.join(", ")
                );
                return 2;
            }
            &plans[0]
        }
    };

    if priority_rank(&opts.priority).is_none() {
        eprintln!(
            "ERROR: invalid priority {:?}; allowed: P0, P1, P2, P3, independent",
            opts.priority
        );
        return 1;
    }
    if !is_allowed_status(&opts.status) {
        eprintln!(
            "ERROR: invalid status {:?}; allowed: {}",
            opts.status,
            ALLOWED_STATUSES.join(", ")
        );
        return 1;
    }

    let existing_cards = match load_tasks_from_disk(&plans) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };
    let archived_task_ids = match load_archived_task_ids(repo_root) {
        Ok(ids) => ids,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };

    let task_id = match &opts.id {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || !trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                eprintln!(
                    "ERROR: invalid task id {trimmed:?}; use ASCII letters, digits, '-', or '_'."
                );
                return 1;
            }
            if existing_cards.iter().any(|card| card.id == trimmed)
                || archived_task_ids.contains(trimmed)
            {
                eprintln!(
                    "ERROR: task id {trimmed:?} already exists in active tasks or docs/archive/tasks."
                );
                return 1;
            }
            trimmed.to_string()
        }
        None => next_sequential_task_id(
            existing_cards
                .iter()
                .map(|card| card.id.as_str())
                .chain(archived_task_ids.iter().map(String::as_str)),
        ),
    };

    if let Err(e) = fs::create_dir_all(&target_plan.tasks_dir) {
        eprintln!(
            "ERROR: failed to create {}: {e}",
            target_plan.tasks_dir.display()
        );
        return 1;
    }

    let today = &time_util::format_utc_iso(time_util::now_epoch_secs())[..10];
    let title_clean = opts.title.trim();
    let summary_clean = opts
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(title_clean);
    let deps_inline = opts.depends_on.join(", ");
    let plan_line = if plans.len() > 1 {
        format!("plan: {}\n", target_plan.name)
    } else {
        String::new()
    };

    let card_path = {
        let card_path = target_plan.tasks_dir.join(format!("{task_id}.md"));
        let content = format!(
            "---\n\
id: {task_id}\n\
{plan_line}title: {}\n\
priority: {}\n\
status: {}\n\
depends_on: [{deps_inline}]\n\
updated: {today}\n\
summary: {}\n\
---\n\n\
# {task_id}: {title_clean}\n\n\
## Goal\n\n\
- Describe the user-visible outcome in 1-3 short sentences.\n\n\
## Non-Goals (Out of Scope)\n\n\
- List adjacent changes explicitly excluded from this task.\n\n\
## Approach & Touched Modules\n\n\
- Identify modules, files, and architectural boundaries affected.\n\n\
## Acceptance Checks\n\n\
- [ ] Targeted unit or integration test passes.\n\
- [ ] Fast preflight gates (`Invoke-FastGates.ps1` / `fast-gates.sh`) pass.\n",
            yaml_quote_if_needed(title_clean),
            opts.priority,
            opts.status,
            yaml_quote_if_needed(summary_clean)
        );

        match write_lf_new_atomic(&card_path, &content) {
            Ok(Some(warning)) => {
                eprintln!("WARNING: {warning}");
                card_path
            }
            Ok(None) => card_path,
            Err(ExclusiveWriteError::AlreadyExists) => {
                if opts.id.is_some() {
                    eprintln!("ERROR: card already exists at {}", card_path.display());
                } else {
                    eprintln!(
                        "ERROR: generated task id {task_id:?} conflicted during creation; retry `plan new`."
                    );
                }
                return 1;
            }
            Err(ExclusiveWriteError::Failed(error)) => {
                eprintln!("ERROR: {error}");
                return 1;
            }
        }
    };

    let rel_card = git::to_repo_posix(repo_root, &card_path)
        .unwrap_or_else(|_| card_path.display().to_string());
    println!("Created {rel_card}");

    if opts.sync {
        return sync_or_validate(repo_root, config, false, false, false);
    }
    0
}

fn next_sequential_task_id<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    let mut max_num = 0u32;
    for id in ids {
        if let Some(num_str) = id.strip_prefix("T-").or_else(|| id.strip_prefix("t-")) {
            if let Ok(n) = num_str.parse::<u32>() {
                if n > max_num {
                    max_num = n;
                }
            }
        }
    }
    format!("T-{:03}", max_num + 1)
}

fn yaml_quote_if_needed(s: &str) -> String {
    if s.contains([':', '#', '[', ']', '{', '}', '"', '\'']) {
        format!("\"{}\"", s.replace('"', "'"))
    } else {
        s.to_string()
    }
}

pub(crate) fn paths_equal_platform(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.replace('/', "\\")
            .eq_ignore_ascii_case(&b.replace('/', "\\"))
    } else {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_atomic_publication_allows_only_one_concurrent_writer() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-workspaces")
            .join(format!(
                "atomic-new-{}-{}",
                std::process::id(),
                NEW_FILE_NONCE.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&root).expect("create test directory");
        let target = root.join("T-SHARED.md");
        let writers = 12;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(writers));
        let handles: Vec<_> = (0..writers)
            .map(|writer| {
                let target = target.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    write_lf_new_atomic(&target, &format!("writer-{writer}"))
                })
            })
            .collect();

        let mut published = 0;
        let mut conflicts = 0;
        for handle in handles {
            match handle.join().expect("writer thread") {
                Ok(_) => published += 1,
                Err(ExclusiveWriteError::AlreadyExists) => conflicts += 1,
                Err(ExclusiveWriteError::Failed(error)) => panic!("{error}"),
            }
        }

        assert_eq!(published, 1);
        assert_eq!(conflicts, writers - 1);
        assert!(fs::read_to_string(&target)
            .expect("read published card")
            .starts_with("writer-"));
        let entries: Vec<_> = fs::read_dir(&root)
            .expect("read test directory")
            .map(Result::unwrap)
            .collect();
        assert_eq!(entries.len(), 1, "temporary files must be cleaned up");
        fs::remove_dir_all(root).expect("remove test directory");
    }

    #[test]
    fn parses_task_frontmatter_and_inline_list() {
        let md = "---\n\
id: T-001\n\
title: \"Initial setup\"\n\
priority: P1\n\
status: ready\n\
depends_on: [T-000, 'T-BASE']\n\
updated: 2026-11-28\n\
summary: Bootstrap core pack\n\
---\n\n# Body\n";
        let fm = parse_frontmatter_text(md, "T-001.md").expect("valid frontmatter");
        let mut seen = BTreeMap::new();
        let card = build_card(fm, Path::new("docs/tasks/T-001.md"), "roadmap", &mut seen)
            .expect("valid card");
        assert_eq!(card.id, "T-001");
        assert_eq!(card.plan, "roadmap");
        assert_eq!(card.depends_on, vec!["T-000", "T-BASE"]);
    }

    #[test]
    fn parses_inline_comments_without_truncating_quoted_or_embedded_hashes() {
        let md = "---\n\
id: T-001\n\
title: \"Build #1\" # title note\n\
priority: P1\n\
status: ready # legacy status\n\
depends_on: [T-000] # dependency note\n\
updated: 2026-11-28\n\
summary: hash#tag\n\
---\n";
        let fm = parse_frontmatter_text(md, "T-001.md").expect("valid frontmatter");
        let mut seen = BTreeMap::new();
        let card = build_card(fm, Path::new("docs/tasks/T-001.md"), "roadmap", &mut seen)
            .expect("valid card");
        assert_eq!(card.title, "Build #1");
        assert_eq!(card.status, "ready");
        assert_eq!(card.depends_on, vec!["T-000"]);
        assert_eq!(card.summary, "hash#tag");
    }
}
