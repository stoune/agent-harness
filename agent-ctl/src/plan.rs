use crate::config::{HarnessConfig, ResolvedPlan};
use crate::git;
use crate::time_util;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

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
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ClaimsFile {
    pub version: u32,
    #[serde(default)]
    pub claims: BTreeMap<String, ClaimEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimEntry {
    pub worktree: String,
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

#[derive(Debug, Clone)]
pub struct StatusOptions {
    pub plan: Option<String>,
    pub ready_only: bool,
}

#[derive(Debug, Clone)]
pub struct ClaimOptions {
    pub task_id: String,
    pub status: String,
    pub ttl_minutes: i64,
    pub note: String,
    pub force: bool,
}

#[derive(Debug, Clone)]
pub struct ProgressOptions {
    pub task_id: String,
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
struct RawFrontmatter {
    scalars: BTreeMap<String, String>,
    lists: BTreeMap<String, Vec<String>>,
}

fn parse_frontmatter_text(raw_text: &str, source_label: &str) -> Result<RawFrontmatter, String> {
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
        let val = v_raw.trim();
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

fn build_card(
    fm: RawFrontmatter,
    md_file: &Path,
    expected_plan: &str,
    seen_ids: &mut BTreeMap<String, PathBuf>,
) -> Result<TaskCard, String> {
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
        path: md_file.to_path_buf(),
    })
}

fn sort_cards(mut cards: Vec<TaskCard>) -> Vec<TaskCard> {
    cards.sort_by(|a, b| {
        let pa = priority_rank(&a.priority).unwrap_or(99);
        let pb = priority_rank(&b.priority).unwrap_or(99);
        pa.cmp(&pb)
            .then_with(|| status_rank(&a.status).cmp(&status_rank(&b.status)))
            .then_with(|| a.id.cmp(&b.id))
    });
    cards
}

pub fn load_tasks_from_disk(plans: &[ResolvedPlan]) -> Result<Vec<TaskCard>, String> {
    let mut cards = Vec::new();
    let mut seen_ids = BTreeMap::new();
    for plan in plans {
        if !plan.tasks_dir.is_dir() {
            continue;
        }
        let mut md_files: Vec<PathBuf> = fs::read_dir(&plan.tasks_dir)
            .map_err(|e| format!("failed to read {}: {e}", plan.tasks_dir.display()))?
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
        for md_file in md_files {
            let text = fs::read_to_string(&md_file)
                .map_err(|e| format!("failed to read {}: {e}", md_file.display()))?;
            let fm = parse_frontmatter_text(&text, &md_file.display().to_string())?;
            cards.push(build_card(fm, &md_file, &plan.name, &mut seen_ids)?);
        }
    }
    Ok(sort_cards(cards))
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

pub fn load_active_claims(repo_root: &Path) -> BTreeMap<String, ClaimEntry> {
    let Ok(common_dir) = git::git_common_dir(repo_root) else {
        return BTreeMap::new();
    };
    let cp = common_dir.join("agent-claims.json");
    if !cp.is_file() {
        return BTreeMap::new();
    }
    let Ok(raw) = fs::read_to_string(&cp) else {
        return BTreeMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<ClaimsFile>(&raw) else {
        return BTreeMap::new();
    };

    let now = time_util::now_epoch_secs();
    let mut active = BTreeMap::new();
    for (task_id, entry) in parsed.claims {
        if let Some(exp) = time_util::parse_iso_utc_epoch(&entry.expires_at_utc) {
            if exp > now {
                active.insert(task_id, entry);
            }
        }
    }
    active
}

fn save_claims(repo_root: &Path, claims: BTreeMap<String, ClaimEntry>) -> Result<(), String> {
    let common_dir = git::git_common_dir(repo_root)?;
    let cp = common_dir.join("agent-claims.json");
    let payload = ClaimsFile { version: 1, claims };
    let mut json =
        serde_json::to_string_pretty(&payload).map_err(|e| format!("json serialize error: {e}"))?;
    json.push('\n');
    write_lf_atomic(&cp, &json)
}

struct ClaimsLock {
    path: PathBuf,
}

impl ClaimsLock {
    fn acquire(repo_root: &Path) -> Result<Self, String> {
        let common_dir = git::git_common_dir(repo_root)?;
        let lock_path = common_dir.join("agent-claims.lock");
        for _ in 0..100 {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(_) => return Ok(Self { path: lock_path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    if let Ok(meta) = fs::metadata(&lock_path) {
                        if let Ok(modified) = meta.modified() {
                            if modified
                                .elapsed()
                                .map(|d| d.as_secs() > 30)
                                .unwrap_or(false)
                            {
                                let _ = fs::remove_file(&lock_path);
                                continue;
                            }
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                Err(e) => {
                    return Err(format!(
                        "failed to acquire lock {}: {e}",
                        lock_path.display()
                    ));
                }
            }
        }
        Err(format!(
            "timed out waiting for claims lock {}",
            lock_path.display()
        ))
    }
}

impl Drop for ClaimsLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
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
    let claims = load_active_claims(repo_root);

    if !claims.is_empty() {
        println!("=== Active parallel session state ($GIT_COMMON_DIR/agent-claims.json) ===");
        for (tid, info) in &claims {
            let chk_str = if info.checks.is_empty() {
                String::new()
            } else {
                format!(" | checks={}", info.checks.len())
            };
            println!(
                "  [CLAIMED:{}] {tid}: worktree={} | expires={}{chk_str} | note={}",
                info.live_status, info.worktree, info.expires_at_utc, info.note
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

    let _lock = match ClaimsLock::acquire(repo_root) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };
    let mut claims = load_active_claims(repo_root);
    let wt = worktree_owner_string(repo_root);
    if let Some(existing) = claims.get(&opts.task_id) {
        if !paths_equal_platform(&existing.worktree, &wt) && !opts.force {
            eprintln!(
                "ERROR: {} is already claimed by {} until {} ({}).",
                opts.task_id, existing.worktree, existing.expires_at_utc, existing.note
            );
            return 2;
        }
    }

    let now = time_util::now_epoch_secs();
    let now_iso = time_util::format_utc_iso(now);
    let exp_iso = time_util::format_utc_iso(now + opts.ttl_minutes.max(1) * 60);
    let prev_checks = claims
        .get(&opts.task_id)
        .map(|c| c.checks.clone())
        .unwrap_or_default();

    claims.insert(
        opts.task_id.clone(),
        ClaimEntry {
            worktree: wt.clone(),
            host: local_hostname(),
            live_status: opts.status.clone(),
            claimed_at_utc: now_iso.clone(),
            updated_at_utc: now_iso,
            expires_at_utc: exp_iso.clone(),
            note: opts.note.clone(),
            checks: prev_checks,
        },
    );

    if let Err(e) = save_claims(repo_root, claims) {
        eprintln!("ERROR: {e}");
        return 1;
    }
    println!(
        "Claimed {} ({}) for {} until {}.",
        opts.task_id, opts.status, wt, exp_iso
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

    let _lock = match ClaimsLock::acquire(repo_root) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };
    let mut claims = load_active_claims(repo_root);
    let wt = worktree_owner_string(repo_root);
    if let Some(existing) = claims.get(&opts.task_id) {
        if !paths_equal_platform(&existing.worktree, &wt) && !opts.force {
            eprintln!(
                "ERROR: {} is claimed by another worktree ({}).",
                opts.task_id, existing.worktree
            );
            return 2;
        }
    }

    let now = time_util::now_epoch_secs();
    let now_iso = time_util::format_utc_iso(now);
    let exp_iso = time_util::format_utc_iso(now + opts.ttl_minutes.max(1) * 60);

    let mut entry = claims.remove(&opts.task_id).unwrap_or_else(|| ClaimEntry {
        worktree: wt,
        host: local_hostname(),
        live_status: "in_progress".to_string(),
        claimed_at_utc: now_iso.clone(),
        updated_at_utc: now_iso.clone(),
        expires_at_utc: exp_iso.clone(),
        note: String::new(),
        checks: Vec::new(),
    });

    if let Some(st) = &opts.status {
        entry.live_status = st.clone();
    }
    if let Some(note) = &opts.note {
        entry.note = note.clone();
    }
    for chk in &opts.checks {
        entry.checks.push(chk.clone());
    }
    if entry.checks.len() > 20 {
        let drop_count = entry.checks.len() - 20;
        entry.checks.drain(0..drop_count);
    }
    entry.updated_at_utc = now_iso;
    entry.expires_at_utc = exp_iso;

    let live = entry.live_status.clone();
    claims.insert(opts.task_id.clone(), entry);
    if let Err(e) = save_claims(repo_root, claims) {
        eprintln!("ERROR: {e}");
        return 1;
    }
    println!(
        "Updated untracked live progress for {} (status={live}).",
        opts.task_id
    );
    0
}

pub fn cmd_release(repo_root: &Path, task_id: &str, force: bool) -> i32 {
    let _lock = match ClaimsLock::acquire(repo_root) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };
    let mut claims = load_active_claims(repo_root);
    let wt = worktree_owner_string(repo_root);
    if let Some(existing) = claims.get(task_id) {
        if !paths_equal_platform(&existing.worktree, &wt) && !force {
            eprintln!(
                "ERROR: {task_id} is claimed by another worktree ({}). Pass --force to override.",
                existing.worktree
            );
            return 2;
        }
    }
    if claims.remove(task_id).is_some() {
        if let Err(e) = save_claims(repo_root, claims) {
            eprintln!("ERROR: {e}");
            return 1;
        }
        println!("Released {task_id}.");
    } else {
        println!("{task_id} had no active claim.");
    }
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
            if existing_cards.iter().any(|c| c.id == trimmed) {
                eprintln!("ERROR: task id {trimmed:?} already exists.");
                return 1;
            }
            trimmed.to_string()
        }
        None => next_sequential_task_id(&existing_cards),
    };

    if let Err(e) = fs::create_dir_all(&target_plan.tasks_dir) {
        eprintln!(
            "ERROR: failed to create {}: {e}",
            target_plan.tasks_dir.display()
        );
        return 1;
    }

    let card_path = target_plan.tasks_dir.join(format!("{task_id}.md"));
    if card_path.exists() {
        eprintln!("ERROR: card already exists at {}", card_path.display());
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

    if let Err(e) = write_lf_atomic(&card_path, &content) {
        eprintln!("ERROR: {e}");
        return 1;
    }

    let rel_card = git::to_repo_posix(repo_root, &card_path)
        .unwrap_or_else(|_| card_path.display().to_string());
    println!("Created {rel_card}");

    if opts.sync {
        return sync_or_validate(repo_root, config, false, false, false);
    }
    0
}

fn next_sequential_task_id(existing_cards: &[TaskCard]) -> String {
    let mut max_num = 0u32;
    for card in existing_cards {
        if let Some(num_str) = card
            .id
            .strip_prefix("T-")
            .or_else(|| card.id.strip_prefix("t-"))
        {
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

fn paths_equal_platform(a: &str, b: &str) -> bool {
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
}
