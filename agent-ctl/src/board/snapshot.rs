//! Gathers cards from every worktree and claims from Git refs. Writes nothing.

use super::{pick_copy, place, Attention, ClaimFacts, Column, Copy};
use crate::config::{HarnessConfig, ResolvedPlan};
use crate::git;
use crate::plan::{self, ClaimEntry, TaskCard, CLOSED_STATUSES};
use crate::time_util;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: u32,
    pub project: String,
    pub generated_at: String,
    pub selected_worktree: String,
    pub complete: bool,
    pub worktrees: Vec<WorktreeView>,
    pub cards: Vec<CardView>,
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Serialize)]
pub struct WorktreeView {
    pub label: String,
    pub selected: bool,
    pub available: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardView {
    pub id: String,
    pub plan: String,
    pub title: String,
    pub summary: String,
    pub priority: String,
    pub status: String,
    pub state: Option<String>,
    pub updated: String,
    pub path: String,
    pub revision: String,
    pub worktree: String,
    pub column: Column,
    pub attention: Option<Attention>,
    pub unclaimed: bool,
    pub depends_on: Vec<String>,
    pub blockers: Vec<Blocker>,
    pub claim: Option<ClaimView>,
    /// Absolute path of the picked copy, for the local server. Never serialized.
    #[serde(skip)]
    pub(super) file: PathBuf,
}

#[derive(Debug, Serialize)]
pub struct Blocker {
    pub id: String,
    pub reason: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaimView {
    /// `null` when the agent did not name itself.
    pub agent: Option<String>,
    pub worktree: Option<String>,
    pub live_status: String,
    pub claimed_at: String,
    pub updated_at: String,
    pub expires_at: String,
    pub expired: bool,
    pub note: String,
    pub checks: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

#[derive(Default)]
struct Report {
    diagnostics: Vec<Diagnostic>,
    incomplete: bool,
}

impl Report {
    /// An informational finding; the snapshot stays complete.
    fn note(
        &mut self,
        code: &'static str,
        message: String,
        worktree: Option<&str>,
        task: Option<&str>,
    ) {
        self.diagnostics.push(Diagnostic {
            code,
            message,
            worktree: worktree.map(str::to_string),
            task: task.map(str::to_string),
        });
    }

    /// Some data could not be read.
    fn fail(
        &mut self,
        code: &'static str,
        message: String,
        worktree: Option<&str>,
        task: Option<&str>,
    ) {
        self.incomplete = true;
        self.note(code, message, worktree, task);
    }
}

struct Worktree {
    path: PathBuf,
    listed_path: String,
    head: String,
    label: String,
    selected: bool,
    available: bool,
}

struct LoadedCard {
    card: TaskCard,
    worktree: usize,
    path: String,
    revision: String,
    counted: bool,
}

pub fn build(repo_root: &Path) -> Result<Snapshot, String> {
    let root = git::clean_path(repo_root);
    let worktrees = list_worktrees(&root)?;
    let selected = worktrees
        .iter()
        .position(|worktree| worktree.selected)
        .ok_or_else(|| "the current directory is not a listed Git worktree".to_string())?;
    let config = HarnessConfig::load(&worktrees[selected].path)?;
    let mut report = Report::default();

    let (claims, claim_errors) = plan::load_claims_tolerant(&root).unwrap_or_else(|error| {
        report.fail("claims_unreadable", error, None, None);
        (BTreeMap::new(), Vec::new())
    });
    let mut unreadable_claims = BTreeSet::new();
    for error in claim_errors {
        report.fail(
            "claim_unreadable",
            format!("{}: {}", error.reference, error.message),
            None,
            error.task_id.as_deref(),
        );
        unreadable_claims.extend(error.task_id);
    }
    let owners: BTreeMap<&str, usize> = claims
        .iter()
        .filter_map(|(task_id, entry)| {
            worktrees
                .iter()
                .position(|w| {
                    plan::paths_equal_platform(
                        &w.path.to_string_lossy(),
                        &git::clean_path(Path::new(&entry.worktree)).to_string_lossy(),
                    )
                })
                .map(|index| (task_id.as_str(), index))
        })
        .collect();

    let now = time_util::now_epoch_secs();

    let mut copies: BTreeMap<String, Vec<LoadedCard>> = BTreeMap::new();
    for (index, worktree) in worktrees.iter().enumerate() {
        if !worktree.available {
            report.note(
                "worktree_unavailable",
                "worktree directory is missing".to_string(),
                Some(&worktree.label),
                None,
            );
            continue;
        }
        let other_config;
        let worktree_config = if index == selected {
            &config
        } else {
            match HarnessConfig::load(&worktree.path) {
                Ok(loaded) => {
                    other_config = loaded;
                    &other_config
                }
                Err(error) => {
                    report.fail("config_invalid", error, Some(&worktree.label), None);
                    continue;
                }
            }
        };
        let plans = worktree_config.resolved_plans(&worktree.path);
        // `None` means every card of this worktree counts.
        let changed = if index == selected {
            None
        } else {
            match changed_since_base(worktree, &worktrees[selected].head, &plans) {
                Ok(Some(changed)) => Some(changed),
                Ok(None) => {
                    report.note(
                        "no_merge_base",
                        "no merge base with the selected worktree; all cards count".to_string(),
                        Some(&worktree.label),
                        None,
                    );
                    None
                }
                Err(error) => {
                    report.fail("worktree_unreadable", error, Some(&worktree.label), None);
                    Some(BTreeSet::new())
                }
            }
        };
        let is_counted = |path: &str| {
            changed
                .as_ref()
                .is_none_or(|set| set.contains(&path_key(path)))
        };
        let (cards, errors) = plan::load_tasks_tolerant(&plans);
        for error in errors {
            let path = relative_path(&worktree.path, &error.path);
            let stem = error.path.file_stem().and_then(|s| s.to_str());
            let owned = stem.is_some_and(|stem| owners.get(stem) == Some(&index));
            // A broken file that an old branch never touched is not active work.
            if is_counted(&path) || owned || error.path.is_dir() {
                report.fail("card_invalid", error.message, Some(&worktree.label), stem);
            }
        }
        for (card, text) in cards {
            let path = relative_path(&worktree.path, &card.path);
            copies.entry(card.id.clone()).or_default().push(LoadedCard {
                counted: is_counted(&path),
                revision: format!("{:x}", Sha256::digest(text.as_bytes())),
                worktree: index,
                path,
                card,
            });
        }
    }

    let archived: BTreeMap<String, TaskCard> =
        match plan::load_archived_tasks(&worktrees[selected].path) {
            Ok(cards) => cards
                .into_iter()
                .map(|card| (card.id.clone(), card))
                .collect(),
            Err(error) => {
                report.fail(
                    "archive_unreadable",
                    error,
                    Some(&worktrees[selected].label),
                    None,
                );
                BTreeMap::new()
            }
        };

    let mut picked: Vec<LoadedCard> = Vec::new();
    for (task_id, mut candidates) in copies {
        // An expired claim must not hide newer work or bring back an archived card.
        let claimed = claims
            .get(&task_id)
            .is_some_and(|entry| !is_expired(entry, now));
        if !claimed
            && archived.contains_key(&task_id)
            && !candidates.iter().any(|c| c.worktree == selected)
        {
            continue;
        }
        let owner = owners.get(task_id.as_str()).copied().filter(|_| claimed);
        let views: Vec<Copy<'_>> = candidates
            .iter()
            .map(|c| Copy {
                label: &worktrees[c.worktree].label,
                status: &c.card.status,
                selected: c.worktree == selected,
                counted: c.counted,
                claim_owner: owner == Some(c.worktree),
            })
            .collect();
        let Some(winner) = pick_copy(&views) else {
            continue;
        };
        let compared: Vec<&Copy<'_>> = views
            .iter()
            .filter(|v| v.counted || v.claim_owner)
            .collect();
        if compared.iter().any(|v| v.status != compared[0].status) {
            let list: Vec<String> = compared
                .iter()
                .map(|v| format!("{}={}", v.label, v.status))
                .collect();
            report.note(
                "card_differs",
                format!("card status differs: {}", list.join(", ")),
                None,
                Some(&task_id),
            );
        }
        picked.push(candidates.swap_remove(winner));
    }
    picked.sort_by(|a, b| plan::compare_cards(&a.card, &b.card));

    let statuses: BTreeMap<String, String> = archived
        .values()
        .chain(picked.iter().map(|loaded| &loaded.card))
        .map(|card| (card.id.clone(), card.status.clone()))
        .collect();
    for task_id in claims.keys() {
        if !statuses.contains_key(task_id) {
            report.note(
                "claim_without_card",
                "a claim exists, but no card was found for it".to_string(),
                None,
                Some(task_id),
            );
        }
    }
    let cards: Vec<CardView> = picked
        .into_iter()
        .map(|loaded| {
            let unreadable = unreadable_claims.contains(&loaded.card.id);
            let claim = claims.get(&loaded.card.id);
            if let Some(entry) = claim {
                let owner = owners.get(loaded.card.id.as_str());
                if !owner.is_some_and(|&index| worktrees[index].available) {
                    report.note(
                        "claim_worktree_missing",
                        "the claim owner is not an available worktree".to_string(),
                        None,
                        Some(&loaded.card.id),
                    );
                }
                let label = owner.map(|&index| worktrees[index].label.clone());
                card_view(
                    loaded,
                    &worktrees,
                    Some((entry, label)),
                    unreadable,
                    &statuses,
                    now,
                    &mut report,
                )
            } else {
                card_view(
                    loaded,
                    &worktrees,
                    None,
                    unreadable,
                    &statuses,
                    now,
                    &mut report,
                )
            }
        })
        .collect();

    redact(&mut report.diagnostics, &root, &worktrees);
    Ok(Snapshot {
        version: 1,
        project: config.project_label(&worktrees[selected].path),
        generated_at: time_util::format_utc_iso(now),
        selected_worktree: worktrees[selected].label.clone(),
        complete: !report.incomplete,
        worktrees: worktrees
            .iter()
            .map(|w| WorktreeView {
                label: w.label.clone(),
                selected: w.selected,
                available: w.available,
            })
            .collect(),
        cards,
        diagnostics: report.diagnostics,
    })
}

fn is_expired(entry: &ClaimEntry, now: i64) -> bool {
    time_util::parse_iso_utc_epoch(&entry.expires_at_utc).is_none_or(|expiry| expiry <= now)
}

fn card_view(
    loaded: LoadedCard,
    worktrees: &[Worktree],
    claim: Option<(&ClaimEntry, Option<String>)>,
    claim_unreadable: bool,
    statuses: &BTreeMap<String, String>,
    now: i64,
    report: &mut Report,
) -> CardView {
    let card = loaded.card;
    let claim = claim.map(|(entry, worktree)| ClaimView {
        agent: entry.agent.clone(),
        worktree,
        live_status: entry.live_status.clone(),
        claimed_at: entry.claimed_at_utc.clone(),
        updated_at: entry.updated_at_utc.clone(),
        expires_at: entry.expires_at_utc.clone(),
        expired: is_expired(entry, now),
        note: entry.note.clone(),
        checks: entry.checks.clone(),
    });
    let mut blockers = Vec::new();
    for dependency in &card.depends_on {
        let reason = match statuses.get(dependency) {
            Some(status) if CLOSED_STATUSES.contains(&status.as_str()) => continue,
            Some(_) => "open",
            None => {
                report.note(
                    "dependency_missing",
                    format!("dependency {dependency:?} has no card"),
                    None,
                    Some(&card.id),
                );
                "missing"
            }
        };
        blockers.push(Blocker {
            id: dependency.clone(),
            reason,
        });
    }
    let placement = place(
        &card.status,
        claim.as_ref().map(|claim| ClaimFacts {
            live_status: &claim.live_status,
            note: &claim.note,
            expired: claim.expired,
        }),
        claim_unreadable,
        !blockers.is_empty(),
    );
    CardView {
        id: card.id,
        plan: card.plan,
        title: card.title,
        summary: card.summary,
        priority: card.priority,
        status: card.status,
        state: card.workflow_binding.map(|binding| binding.workflow_state),
        updated: card.updated,
        path: loaded.path,
        revision: loaded.revision,
        worktree: worktrees[loaded.worktree].label.clone(),
        column: placement.column,
        attention: placement.attention,
        unclaimed: placement.unclaimed,
        depends_on: card.depends_on,
        blockers,
        claim,
        file: card.path,
    }
}

/// Runs a read-only Git command in `dir`, ignoring repository overrides that a
/// calling Git hook may have exported.
fn run(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Result<std::process::Output, String> {
    let fail = |error: std::io::Error| format!("failed to execute git {}: {error}", args.join(" "));
    let mut command = Command::new("git");
    command
        .args(["--no-optional-locks", "--no-pager"])
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(fail)?;
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(data).map_err(fail)?;
    }
    child.wait_with_output().map_err(fail)
}

fn output(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Result<String, String> {
    let result = run(dir, args, stdin)?;
    if !result.status.success() {
        return Err(format!(
            "git {} exited with {}: {}",
            args.join(" "),
            result.status,
            String::from_utf8_lossy(&result.stderr).trim()
        ));
    }
    String::from_utf8(result.stdout)
        .map_err(|error| format!("non-UTF8 output from git {}: {error}", args.join(" ")))
}

fn list_worktrees(root: &Path) -> Result<Vec<Worktree>, String> {
    let listing = output(root, &["worktree", "list", "--porcelain"], None)?;
    let mut worktrees = Vec::new();
    let mut labels = BTreeSet::new();
    for block in listing.replace("\r\n", "\n").split("\n\n") {
        let mut listed_path = None;
        let mut head = "";
        let mut branch = None;
        let mut bare = false;
        let mut prunable = false;
        for line in block.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "worktree" => listed_path = Some(value.to_string()),
                "HEAD" => head = value,
                "branch" => branch = Some(value.strip_prefix("refs/heads/").unwrap_or(value)),
                "bare" => bare = true,
                "prunable" => prunable = true,
                _ => {}
            }
        }
        let Some(listed_path) = listed_path else {
            continue;
        };
        if bare {
            continue;
        }
        let base = branch
            .map(str::to_string)
            .unwrap_or_else(|| format!("detached@{}", head.get(..7).unwrap_or(head)));
        let mut label = base.clone();
        let mut number = 1;
        while !labels.insert(label.clone()) {
            number += 1;
            label = format!("{base}#{number}");
        }
        let path = git::clean_path(Path::new(&listed_path));
        let selected = plan::paths_equal_platform(&path.to_string_lossy(), &root.to_string_lossy());
        worktrees.push(Worktree {
            available: selected || (!prunable && path.is_dir()),
            selected,
            head: head.to_string(),
            listed_path,
            path,
            label,
        });
    }
    Ok(worktrees)
}

/// Card files under the tasks directories whose content differs from the merge
/// base, plus untracked ones. `None` when there is no merge base.
///
/// `git diff` can rewrite the index even with `--no-optional-locks`, so this
/// uses the `diff-index` plumbing command. It also lists files that only have a
/// new timestamp, so each candidate is confirmed by its object ID.
fn changed_since_base(
    worktree: &Worktree,
    selected_head: &str,
    plans: &[ResolvedPlan],
) -> Result<Option<BTreeSet<String>>, String> {
    let dir = &worktree.path;
    let merge_base = run(dir, &["merge-base", &worktree.head, selected_head], None)?;
    if !merge_base.status.success() {
        return Ok(None);
    }
    let base = String::from_utf8_lossy(&merge_base.stdout)
        .trim()
        .to_string();
    let tasks_dirs: Vec<String> = plans
        .iter()
        .map(|plan| {
            let relative = relative_path(dir, &plan.tasks_dir);
            if relative.is_empty() {
                ".".to_string()
            } else {
                relative
            }
        })
        .collect();
    if tasks_dirs.is_empty() {
        return Ok(Some(BTreeSet::new()));
    }
    let with_dirs = |head: &[&str]| -> Result<String, String> {
        let mut args = head.to_vec();
        args.push("--");
        args.extend(tasks_dirs.iter().map(String::as_str));
        output(dir, &args, None)
    };

    let tracked = with_dirs(&["diff-index", "--name-only", "-z", "--no-renames", &base])?;
    let untracked = with_dirs(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    let tree = with_dirs(&["ls-tree", "-r", "-z", &base])?;
    let base_blobs: BTreeMap<&str, &str> = tree
        .split('\0')
        .filter_map(|entry| {
            let (meta, path) = entry.split_once('\t')?;
            Some((path, meta.split(' ').nth(2)?))
        })
        .collect();

    let candidates: Vec<&str> = tracked
        .split('\0')
        .chain(untracked.split('\0'))
        .filter(|path| path.to_ascii_lowercase().ends_with(".md") && dir.join(path).is_file())
        .collect();
    let mut changed = BTreeSet::new();
    // Small batches keep both pipes from filling up at once.
    for batch in candidates.chunks(200) {
        let input = format!("{}\n", batch.join("\n"));
        let oids = output(
            dir,
            &["hash-object", "--stdin-paths"],
            Some(input.as_bytes()),
        )?;
        for (path, oid) in batch.iter().zip(oids.lines()) {
            if base_blobs.get(path) != Some(&oid.trim()) {
                changed.insert(path_key(path));
            }
        }
    }
    Ok(Some(changed))
}

fn path_key(path: &str) -> String {
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_string()
    }
}

/// Worktree-relative path with forward slashes. A path outside the worktree is
/// reduced to its file name so that no absolute path leaks.
fn relative_path(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(relative) => git::path_to_posix(relative),
        Err(_) => path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

/// Removes worktree roots and the shared Git directory from diagnostic texts.
fn redact(diagnostics: &mut [Diagnostic], root: &Path, worktrees: &[Worktree]) {
    let mut roots: Vec<(String, &str)> = Vec::new();
    let mut add = |path: &str, replacement: &'static str| {
        let forward = path.trim_end_matches(['/', '\\']).replace('\\', "/");
        if forward.is_empty() {
            return;
        }
        if cfg!(windows) {
            // Debug-formatted paths double each backslash.
            roots.push((forward.replace('/', "\\\\"), replacement));
            roots.push((forward.replace('/', "\\"), replacement));
        }
        roots.push((forward, replacement));
    };
    add(&root.to_string_lossy(), ".");
    for worktree in worktrees {
        add(&worktree.listed_path, ".");
        add(&worktree.path.to_string_lossy(), ".");
    }
    if let Ok(common_dir) = git::git_common_dir(root) {
        add(&common_dir.to_string_lossy(), "<git-dir>");
    }
    // Longest first, so that a nested worktree wins over its parent.
    roots.sort_by_key(|(path, _)| std::cmp::Reverse(path.len()));
    for diagnostic in diagnostics {
        for (path, replacement) in &roots {
            diagnostic.message = replace_root(&diagnostic.message, path, replacement);
        }
    }
}

/// Removes worktree paths from a text, such as the error of a failed `build`.
pub(super) fn redact_text(repo_root: &Path, text: &str) -> String {
    let root = git::clean_path(repo_root);
    let worktrees = list_worktrees(&root).unwrap_or_default();
    let mut wrapped = [Diagnostic {
        code: "",
        message: text.to_string(),
        worktree: None,
        task: None,
    }];
    redact(&mut wrapped, &root, &worktrees);
    let [diagnostic] = wrapped;
    diagnostic.message
}

/// Replaces `root` where it is a whole path prefix: `root/x` becomes `x` and a
/// bare `root` becomes `replacement`.
fn replace_root(text: &str, root: &str, replacement: &str) -> String {
    let fold = |value: &str| {
        if cfg!(windows) {
            value.to_ascii_lowercase()
        } else {
            value.to_string()
        }
    };
    // ASCII folding keeps byte offsets valid for the original text.
    let haystack = fold(text);
    let needle = fold(root);
    let mut result = String::new();
    let mut copied = 0;
    for (start, _) in haystack.match_indices(&needle) {
        if start < copied {
            continue;
        }
        let mut end = start + needle.len();
        let rest = &text[end..];
        if rest
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        result.push_str(&text[copied..start]);
        let separators = rest.len() - rest.trim_start_matches(['/', '\\']).len();
        if separators == 0 {
            result.push_str(replacement);
        } else {
            if replacement != "." {
                result.push_str(replacement);
                result.push('/');
            }
            end += separators;
        }
        copied = end;
    }
    result.push_str(&text[copied..]);
    result
}

#[cfg(test)]
mod tests {
    use super::replace_root;

    #[test]
    fn redaction_replaces_only_whole_path_prefixes() {
        assert_eq!(
            replace_root("read /a/repo/docs/x.md in /a/repo: no", "/a/repo", "."),
            "read docs/x.md in .: no"
        );
        assert_eq!(
            replace_root("/a/repo-linked/x", "/a/repo", "."),
            "/a/repo-linked/x"
        );
    }
}
