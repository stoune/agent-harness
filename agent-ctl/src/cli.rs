use crate::board;
use crate::config::HarnessConfig;
use crate::decisions;
use crate::git;
use crate::hooks;
use crate::lessons;
use crate::plan::{self, ClaimOptions, NewTaskOptions, ProgressOptions, StatusOptions};
use crate::privacy;
use crate::stitch;
use crate::workflow;
use std::env;

mod help;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP_TEXT: &str = help::ROOT;

const PRIVACY_HELP_TEXT: &str = "\
USAGE:
  agent-ctl privacy scan [--staged] [--approve-git-identities <AUTHOR_AND_COMMITTER>]

The scan checks selected privacy patterns, not every credential. Review each
finding; do not hide real sensitive data. Ask the user to review the fragment
and reason before adding an exception.

Without --staged, scan tracked and non-ignored worktree files. With --staged,
scan Git index contents and effective Git identities. If the staged privacy
configuration changes, its target files are also checked from the index.
--approve-git-identities only approves the exact author and committer for this
invocation; it requires --staged and does not suppress file findings.

REGION MARKERS:
For a format that supports comments, put each marker on its own comment line:
  Start: # privacy-scan: ignore-start -- reviewed false positive
  End:   # privacy-scan: ignore-end
Use the format's comment syntax: #, //, --, ;, <!-- -->, or /* */.
Plain standalone marker lines also work. JSON does not support comments.
All content findings between markers are suppressed; keep regions minimal.
Malformed or nested markers report a finding and disable marker suppression
throughout that file.

HASH EXCEPTIONS:
When markers are unsuitable, add a reviewed entry to .github/harness.toml:
  [[privacy.exceptions]]
  path = \"scripts/example.ps1\"
  rule = \"possible-commit-author-or-private-email\"
  line_count = 1
  sha256 = \"<replace-with-64-lowercase-hex-digits>\"
  reason = \"Reviewed false positive\"

Replace the example fields. Use an exact repository-relative path with forward
slashes, not a glob. line_count must be 1..100 and reason must be nonempty.
Choose the rule ID shown in the finding:
  secret-like-env-reference
  local-absolute-user-path
  private-network-address
  possible-commit-author-or-private-email
The first ID corresponds to the secret-like environment-reference finding.
The other IDs match their human-readable finding labels.

Compute SHA-256 over the exact UTF-8 bytes of the selected adjacent lines,
joined with LF and no final LF. CRLF is normalized to LF; other whitespace
is preserved. For example, UTF-8 \"hello\" without a newline hashes to
2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824.
The window must occur exactly once. A changed or ambiguous
window produces a finding instead of suppression. Other rules still apply.
The hash does not anonymize the fragment; never put secrets in an exception.
Neither mechanism suppresses file-level environment-file or Git identity checks.
Run the worktree scan after changes, then stage the relevant files and repeat
the scan with --staged.
";

pub fn run_from_args<I, S>(args_iter: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let args: Vec<String> = args_iter.into_iter().map(Into::into).collect();
    if args.len() <= 1 {
        print!("{HELP_TEXT}");
        return 0;
    }

    if let Some(text) = help::resolve(&args[1..]) {
        print!("{text}");
        return 0;
    }

    match args[1].as_str() {
        "-h" | "--help" | "help" => {
            print!("{HELP_TEXT}");
            0
        }
        "-V" | "--version" | "version" => {
            println!("agent-ctl {VERSION}");
            0
        }
        "plan" => dispatch_plan(&args[2..]),
        "board" => dispatch_board(&args[2..]),
        "decision" => dispatch_decision(&args[2..]),
        "workflow" => match workflow::run(&args[2..]) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("ERROR: {error}");
                1
            }
        },
        "hook" => dispatch_hook(&args[2..]),
        "stitch" => dispatch_stitch(&args[2..]),
        "lesson" => dispatch_lesson(&args[2..]),
        "privacy" => dispatch_privacy(&args[2..]),
        unknown => {
            eprintln!("ERROR: unknown command {unknown:?}.\n\n{HELP_TEXT}");
            2
        }
    }
}

fn dispatch_board(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("snapshot") => dispatch_board_snapshot(&args[1..]),
        Some("serve") => dispatch_board_serve(&args[1..]),
        _ => {
            eprintln!(
                "ERROR: unknown `board` subcommand; usage: agent-ctl board (snapshot --json | serve [--port <N>] [--no-open])"
            );
            2
        }
    }
}

fn board_repo_root() -> Result<std::path::PathBuf, String> {
    env::current_dir()
        .map(|cwd| git::resolve_repo_root(&cwd))
        .map_err(|error| format!("cannot determine current directory: {error}"))
}

fn dispatch_board_snapshot(args: &[String]) -> i32 {
    let mut json = false;
    for arg in args {
        if arg != "--json" {
            eprintln!("ERROR: unknown argument for `board snapshot`: {arg:?}");
            return 2;
        }
        json = true;
    }
    if !json {
        eprintln!("ERROR: `agent-ctl board snapshot` requires `--json`.");
        return 2;
    }
    let result = board_repo_root()
        .and_then(|root| board::snapshot::build(&root))
        .and_then(|snapshot| {
            serde_json::to_string_pretty(&snapshot).map_err(|error| format!("JSON error: {error}"))
        });
    match result {
        Ok(text) => {
            println!("{text}");
            0
        }
        Err(error) => {
            eprintln!("ERROR: {error}");
            1
        }
    }
}

fn dispatch_board_serve(args: &[String]) -> i32 {
    let mut port = None;
    let mut open = true;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--no-open" => open = false,
            "--port" if port.is_none() => {
                let value = args.next();
                match value.and_then(|value| value.parse::<u16>().ok()) {
                    Some(number) => port = Some(number),
                    None => {
                        eprintln!("ERROR: `--port` needs a number from 0 to 65535.");
                        return 2;
                    }
                }
            }
            _ => {
                eprintln!("ERROR: unknown argument for `board serve`: {arg:?}");
                return 2;
            }
        }
    }
    let options = board::server::Options {
        port: port.unwrap_or(0),
        open,
    };
    match board_repo_root().and_then(|root| board::server::run(&root, &options)) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("ERROR: {error}");
            1
        }
    }
}

fn dispatch_decision(args: &[String]) -> i32 {
    let cwd = match env::current_dir() {
        Ok(cwd) => cwd,
        Err(error) => {
            eprintln!("ERROR: cannot determine current directory: {error}");
            return 1;
        }
    };
    match decisions::run(&git::resolve_repo_root(&cwd), args) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("ERROR: {error}");
            1
        }
    }
}

fn dispatch_plan(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print!("{HELP_TEXT}");
        return 0;
    }

    let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let repo_root = git::resolve_repo_root(&cwd);
    let config = match HarnessConfig::load(&repo_root) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("ERROR: {e}");
            return 1;
        }
    };

    match args[0].as_str() {
        "validate" => {
            if args.len() > 1 {
                eprintln!("ERROR: `agent-ctl plan validate` takes no extra arguments.");
                return 2;
            }
            plan::sync_or_validate(&repo_root, &config, true, true, false)
        }
        "sync" => {
            let mut check = false;
            let mut from_index = false;
            for arg in &args[1..] {
                match arg.as_str() {
                    "--check" => check = true,
                    "--from-index" => from_index = true,
                    "-h" | "--help" => {
                        print!("{HELP_TEXT}");
                        return 0;
                    }
                    other => {
                        eprintln!("ERROR: unknown flag for `plan sync`: {other:?}");
                        return 2;
                    }
                }
            }
            plan::sync_or_validate(&repo_root, &config, check, false, from_index)
        }
        "status" => {
            let mut plan_filter = None;
            let mut ready_only = false;
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "--ready" => {
                        ready_only = true;
                        i += 1;
                    }
                    "--plan" => {
                        let Some(val) = args.get(i + 1) else {
                            eprintln!("ERROR: `--plan` requires a value.");
                            return 2;
                        };
                        plan_filter = Some(val.clone());
                        i += 2;
                    }
                    "-h" | "--help" => {
                        print!("{HELP_TEXT}");
                        return 0;
                    }
                    other => {
                        eprintln!("ERROR: unknown argument for `plan status`: {other:?}");
                        return 2;
                    }
                }
            }
            plan::cmd_status(
                &repo_root,
                &config,
                &StatusOptions {
                    plan: plan_filter,
                    ready_only,
                },
            )
        }
        "claim" => parse_and_run_claim(&repo_root, &config, &args[1..]),
        "new" => parse_and_run_new(&repo_root, &config, &args[1..]),
        "progress" => parse_and_run_progress(&repo_root, &args[1..]),
        "release" => {
            let mut task_id: Option<String> = None;
            let mut force = false;
            for arg in &args[1..] {
                match arg.as_str() {
                    "--force" => force = true,
                    "-h" | "--help" => {
                        print!("{HELP_TEXT}");
                        return 0;
                    }
                    val if !val.starts_with('-') && task_id.is_none() => {
                        task_id = Some(val.to_string());
                    }
                    other => {
                        eprintln!("ERROR: unexpected argument for `plan release`: {other:?}");
                        return 2;
                    }
                }
            }
            let Some(tid) = task_id else {
                eprintln!("ERROR: usage: agent-ctl plan release <TASK_ID> [--force]");
                return 2;
            };
            plan::cmd_release(&repo_root, &tid, force)
        }
        other => {
            eprintln!("ERROR: unknown `plan` subcommand {other:?}.");
            2
        }
    }
}

fn parse_and_run_new(repo_root: &std::path::Path, config: &HarnessConfig, args: &[String]) -> i32 {
    let mut title: Option<String> = None;
    let mut id: Option<String> = None;
    let mut plan: Option<String> = None;
    let mut priority = "P1".to_string();
    let mut status = "ready".to_string();
    let mut depends_on: Vec<String> = Vec::new();
    let mut summary: Option<String> = None;
    let mut sync = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return 0;
            }
            "--sync" => {
                sync = true;
                i += 1;
            }
            "--id" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--id` requires a value.");
                    return 2;
                };
                id = Some(v.clone());
                i += 2;
            }
            "--plan" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--plan` requires a value.");
                    return 2;
                };
                plan = Some(v.clone());
                i += 2;
            }
            "--priority" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--priority` requires a value.");
                    return 2;
                };
                priority = v.clone();
                i += 2;
            }
            "--status" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--status` requires a value.");
                    return 2;
                };
                status = v.clone();
                i += 2;
            }
            "--summary" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--summary` requires a value.");
                    return 2;
                };
                summary = Some(v.clone());
                i += 2;
            }
            "--depends-on" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--depends-on` requires comma-separated task IDs.");
                    return 2;
                };
                for item in v.split(',') {
                    let clean = item.trim();
                    if !clean.is_empty() {
                        depends_on.push(clean.to_string());
                    }
                }
                i += 2;
            }
            val if !val.starts_with('-') && title.is_none() => {
                title = Some(val.to_string());
                i += 1;
            }
            other => {
                eprintln!("ERROR: unexpected argument for `plan new`: {other:?}");
                return 2;
            }
        }
    }

    let Some(title) = title else {
        eprintln!("ERROR: usage: agent-ctl plan new <TITLE> [options]");
        return 2;
    };

    plan::cmd_new_task(
        repo_root,
        config,
        &NewTaskOptions {
            title,
            id,
            plan,
            priority,
            status,
            depends_on,
            summary,
            sync,
        },
    )
}

fn parse_and_run_claim(
    repo_root: &std::path::Path,
    config: &HarnessConfig,
    args: &[String],
) -> i32 {
    let mut task_id: Option<String> = None;
    let mut agent: Option<String> = None;
    let mut status = "in_progress".to_string();
    let mut ttl_minutes: i64 = 240;
    let mut note = String::new();
    let mut force = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return 0;
            }
            "--force" => {
                force = true;
                i += 1;
            }
            "--agent" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--agent` requires a value.");
                    return 2;
                };
                agent = Some(v.clone());
                i += 2;
            }
            "--status" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--status` requires a value.");
                    return 2;
                };
                status = v.clone();
                i += 2;
            }
            "--ttl-minutes" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--ttl-minutes` requires an integer.");
                    return 2;
                };
                let Ok(parsed) = v.parse::<i64>() else {
                    eprintln!("ERROR: invalid `--ttl-minutes` value {v:?}.");
                    return 2;
                };
                ttl_minutes = parsed;
                i += 2;
            }
            "--note" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--note` requires a value.");
                    return 2;
                };
                note = v.clone();
                i += 2;
            }
            val if !val.starts_with('-') && task_id.is_none() => {
                task_id = Some(val.to_string());
                i += 1;
            }
            other => {
                eprintln!("ERROR: unexpected argument for `plan claim`: {other:?}");
                return 2;
            }
        }
    }

    let Some(task_id) = task_id else {
        eprintln!("ERROR: usage: agent-ctl plan claim <TASK_ID> [options]");
        return 2;
    };

    plan::cmd_claim(
        repo_root,
        config,
        &ClaimOptions {
            task_id,
            agent,
            status,
            ttl_minutes,
            note,
            force,
        },
    )
}

fn parse_and_run_progress(repo_root: &std::path::Path, args: &[String]) -> i32 {
    let mut task_id: Option<String> = None;
    let mut agent: Option<String> = None;
    let mut status: Option<String> = None;
    let mut note: Option<String> = None;
    let mut checks: Vec<String> = Vec::new();
    let mut ttl_minutes: i64 = 240;
    let mut force = false;

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{HELP_TEXT}");
                return 0;
            }
            "--force" => {
                force = true;
                i += 1;
            }
            "--agent" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--agent` requires a value.");
                    return 2;
                };
                agent = Some(v.clone());
                i += 2;
            }
            "--status" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--status` requires a value.");
                    return 2;
                };
                status = Some(v.clone());
                i += 2;
            }
            "--note" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--note` requires a value.");
                    return 2;
                };
                note = Some(v.clone());
                i += 2;
            }
            "--check" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--check` requires a value.");
                    return 2;
                };
                checks.push(v.clone());
                i += 2;
            }
            "--ttl-minutes" => {
                let Some(v) = args.get(i + 1) else {
                    eprintln!("ERROR: `--ttl-minutes` requires an integer.");
                    return 2;
                };
                let Ok(parsed) = v.parse::<i64>() else {
                    eprintln!("ERROR: invalid `--ttl-minutes` value {v:?}.");
                    return 2;
                };
                ttl_minutes = parsed;
                i += 2;
            }
            val if !val.starts_with('-') && task_id.is_none() => {
                task_id = Some(val.to_string());
                i += 1;
            }
            other => {
                eprintln!("ERROR: unexpected argument for `plan progress`: {other:?}");
                return 2;
            }
        }
    }

    let Some(task_id) = task_id else {
        eprintln!("ERROR: usage: agent-ctl plan progress <TASK_ID> [options]");
        return 2;
    };

    plan::cmd_progress(
        repo_root,
        &ProgressOptions {
            task_id,
            agent,
            status,
            note,
            checks,
            ttl_minutes,
            force,
        },
    )
}

fn parse_hook_host(args: &[String]) -> Result<hooks::HookHost, &'static str> {
    match args {
        [] => Ok(hooks::HookHost::Auto),
        [flag, value] if flag == "--host" => hooks::HookHost::parse(value)
            .ok_or("unknown hook host; use auto, copilot, claude, codex, or opencode"),
        _ => Err("expected optional --host <auto|copilot|claude|codex|opencode>"),
    }
}

fn dispatch_hook(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print!("{HELP_TEXT}");
        return 0;
    }

    let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let repo_root = git::resolve_repo_root(&cwd);

    match args[0].as_str() {
        "session-start" | "pre-tool-use" => {
            let host = match parse_hook_host(&args[1..]) {
                Ok(host) => host,
                Err(reason) => {
                    eprintln!("ERROR: {reason}");
                    return 2;
                }
            };
            if args[0] == "session-start" {
                hooks::cmd_session_start_for_host(&repo_root, host)
            } else {
                hooks::cmd_pre_tool_use_for_host(&repo_root, host)
            }
        }
        "commit-msg" => {
            if args.len() != 2 {
                eprintln!("ERROR: usage: agent-ctl hook commit-msg <MESSAGE_FILE>");
                return 2;
            }
            hooks::cmd_commit_msg(&repo_root, std::path::Path::new(&args[1]))
        }
        "normalize-lf" => {
            let mut staged = false;
            let mut worktree = false;
            for arg in &args[1..] {
                match arg.as_str() {
                    "--staged" => staged = true,
                    "--worktree" => worktree = true,
                    "-h" | "--help" => {
                        print!("{HELP_TEXT}");
                        return 0;
                    }
                    other => {
                        eprintln!("ERROR: unknown flag for `hook normalize-lf`: {other:?}");
                        return 2;
                    }
                }
            }
            if staged == worktree {
                eprintln!(
                    "ERROR: specify exactly one of `--staged` or `--worktree` for `hook normalize-lf`."
                );
                return 2;
            }
            hooks::cmd_normalize_lf(&repo_root, staged)
        }
        other => {
            eprintln!("ERROR: unknown `hook` subcommand {other:?}.");
            2
        }
    }
}

fn dispatch_lesson(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print!("{HELP_TEXT}");
        return 0;
    }
    let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let repo_root = git::resolve_repo_root(&cwd);
    match args[0].as_str() {
        "list" => lessons::lesson_list(&repo_root),
        "add" => lessons::lesson_add(&repo_root, &args[1..]),
        other => {
            eprintln!("ERROR: unknown `lesson` subcommand {other:?}.");
            2
        }
    }
}

fn dispatch_privacy(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print!("{PRIVACY_HELP_TEXT}");
        return 0;
    }
    if args[0] != "scan" {
        eprintln!("ERROR: unknown `privacy` subcommand {:?}.", args[0]);
        return 2;
    }
    let mut staged = false;
    let mut approved_identity = None;
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "--staged" => staged = true,
            "--approve-git-identities" => {
                if approved_identity.is_some() || index + 1 >= args.len() {
                    eprintln!(
                        "ERROR: `--approve-git-identities` requires one exact `Author: Name <email>; Committer: Name <email>` value."
                    );
                    return 2;
                }
                approved_identity = Some(args[index + 1].as_str());
                index += 1;
            }
            "-h" | "--help" => {
                print!("{PRIVACY_HELP_TEXT}");
                return 0;
            }
            other => {
                eprintln!("ERROR: unknown flag for `privacy scan`: {other:?}");
                return 2;
            }
        }
        index += 1;
    }
    if approved_identity.is_some() && !staged {
        eprintln!("ERROR: `--approve-git-identities` requires `--staged`.");
        return 2;
    }
    let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let repo_root = git::resolve_repo_root(&cwd);
    privacy::privacy_scan(&repo_root, staged, approved_identity)
}

fn dispatch_stitch(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print!("{HELP_TEXT}");
        return 0;
    }

    match args[0].as_str() {
        "validate-svg" => {
            if args.len() != 2 || args[1].starts_with('-') {
                eprintln!("ERROR: usage: agent-ctl stitch validate-svg <SVG_FILE_OR_DIR>");
                return 2;
            }
            stitch::cmd_validate_svg(std::path::Path::new(&args[1]))
        }
        "extract" => {
            let mut input_dir: Option<String> = None;
            let mut out_dir: Option<String> = None;
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "-h" | "--help" => {
                        print!("{HELP_TEXT}");
                        return 0;
                    }
                    "-o" | "--out" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("ERROR: `--out` requires a directory path.");
                            return 2;
                        };
                        out_dir = Some(v.clone());
                        i += 2;
                    }
                    val if !val.starts_with('-') && input_dir.is_none() => {
                        input_dir = Some(val.to_string());
                        i += 1;
                    }
                    other => {
                        eprintln!("ERROR: unexpected argument for `stitch extract`: {other:?}");
                        return 2;
                    }
                }
            }
            let Some(inp) = input_dir else {
                eprintln!(
                    "ERROR: usage: agent-ctl stitch extract <EXTRACTED_DIR> [--out <OUT_DIR>]"
                );
                return 2;
            };
            stitch::cmd_extract(
                std::path::Path::new(&inp),
                out_dir.as_deref().map(std::path::Path::new),
            )
        }
        "ui-bench" => {
            let mut reference: Option<String> = None;
            let mut candidate: Option<String> = None;
            let mut out_html: Option<String> = None;
            let mut title = "UI Acceptance Review".to_string();
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "-h" | "--help" => {
                        print!("{HELP_TEXT}");
                        return 0;
                    }
                    "--reference" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("ERROR: `--reference` requires a file path.");
                            return 2;
                        };
                        reference = Some(v.clone());
                        i += 2;
                    }
                    "--candidate" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("ERROR: `--candidate` requires a file path.");
                            return 2;
                        };
                        candidate = Some(v.clone());
                        i += 2;
                    }
                    "-o" | "--out" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("ERROR: `--out` requires an output HTML path.");
                            return 2;
                        };
                        out_html = Some(v.clone());
                        i += 2;
                    }
                    "--title" => {
                        let Some(v) = args.get(i + 1) else {
                            eprintln!("ERROR: `--title` requires a value.");
                            return 2;
                        };
                        title = v.clone();
                        i += 2;
                    }
                    other => {
                        eprintln!("ERROR: unexpected argument for `stitch ui-bench`: {other:?}");
                        return 2;
                    }
                }
            }
            let (Some(ref_p), Some(cand_p), Some(out_p)) = (reference, candidate, out_html) else {
                eprintln!(
                    "ERROR: usage: agent-ctl stitch ui-bench --reference <IMG> --candidate <IMG> --out <HTML> [--title <TEXT>]"
                );
                return 2;
            };
            let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let repo_root = git::resolve_repo_root(&cwd);
            stitch::cmd_ui_bench(
                &repo_root,
                std::path::Path::new(&ref_p),
                std::path::Path::new(&cand_p),
                std::path::Path::new(&out_p),
                &title,
            )
        }
        other => {
            eprintln!("ERROR: unknown `stitch` subcommand {other:?}.");
            2
        }
    }
}

#[cfg(test)]
mod hook_host_tests {
    use super::*;
    #[test]
    fn hook_host_flags_are_explicit_and_reject_unknown_arguments() {
        assert_eq!(parse_hook_host(&[]), Ok(hooks::HookHost::Auto));
        assert_eq!(
            parse_hook_host(&["--host".into(), "codex".into()]),
            Ok(hooks::HookHost::Codex)
        );
        assert!(parse_hook_host(&["--host".into()]).is_err());
        assert!(parse_hook_host(&["--host".into(), "unknown".into()]).is_err());
        assert!(parse_hook_host(&["--invalid".into()]).is_err());
    }
}
