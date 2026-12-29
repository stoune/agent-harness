use crate::config::{GuardrailsConfig, HarnessConfig};
use crate::git;
use crate::plan;
use regex_lite::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

/// Copilot CLI and coding agent, then the VS Code Git extension.
const COPILOT_COAUTHOR_TRAILERS: &[&str] = &[
    "Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>",
    "Co-authored-by: Copilot <copilot@github.com>",
];

/// Claude Code, Codex, Cursor, and Aider.
const AGENT_COAUTHOR_EMAILS: &[&str] = &[
    "noreply@anthropic.com",
    "noreply@openai.com",
    "cursoragent@cursor.com",
    "aider@aider.chat",
];

const BINARY_OR_CRLF_SKIP_EXTS: &[&str] = &[
    "bat", "cmd", "png", "ico", "jpg", "jpeg", "webp", "gif", "bmp", "rgba", "ttf", "otf", "woff",
    "woff2", "pdf", "docx", "odt", "xlsx", "pptx", "zip", "tar", "gz", "7z", "rar", "bundle",
    "exe", "dll", "so", "dylib", "lib", "a", "o", "obj", "pdb", "pyd", "node", "pyc", "class",
    "jar", "apk", "aab", "keystore", "jks", "db", "sqlite", "sqlite3", "wasm",
];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionStartOutput {
    additional_context: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreToolUseDecisionOutput {
    permission_decision: &'static str,
    permission_decision_reason: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClaudePreToolUseDecisionOutput {
    hook_specific_output: ClaudeHookSpecificOutput,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeHookSpecificOutput {
    hook_event_name: &'static str,
    permission_decision: &'static str,
    permission_decision_reason: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HookDecision {
    Deny(String),
    Ask(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookHost {
    Auto,
    Copilot,
    Claude,
    Codex,
    OpenCode,
}

impl HookHost {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "copilot" => Some(Self::Copilot),
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "opencode" => Some(Self::OpenCode),
            _ => None,
        }
    }
}

fn hooks_skipped(config: &HarnessConfig) -> bool {
    if env::var("AGENT_SKIP_HOOKS").as_deref() == Ok("1") {
        return true;
    }
    let custom_env = config.guardrails.skip_hooks_env.trim();
    !custom_env.is_empty() && env::var(custom_env).as_deref() == Ok("1")
}

fn git_remote_allowed(config: &HarnessConfig) -> bool {
    if config.guardrails.allow_git_remote {
        return true;
    }
    if env::var("AGENT_ALLOW_GIT_REMOTE").as_deref() == Ok("1") {
        return true;
    }
    let custom_env = config.guardrails.allow_git_remote_env.trim();
    !custom_env.is_empty() && env::var(custom_env).as_deref() == Ok("1")
}

pub fn cmd_session_start(repo_root: &Path) -> i32 {
    cmd_session_start_for_host(repo_root, HookHost::Auto)
}

pub fn cmd_session_start_for_host(repo_root: &Path, host: HookHost) -> i32 {
    let config = HarnessConfig::load(repo_root).unwrap_or_default();
    if hooks_skipped(&config) {
        return 0;
    }
    if git::resolve_git_dir(repo_root).is_none() {
        return 0;
    }
    ensure_unix_hook_exec_bits(repo_root);

    let label = config.project_label(repo_root);
    let branch = git::current_branch(repo_root);
    let linked_wt = git::is_linked_worktree(repo_root);
    let claims = match plan::load_active_claims(repo_root) {
        Ok(claims) => claims,
        Err(error) => {
            eprintln!("ERROR: {error}");
            return 1;
        }
    };

    let plans = config.resolved_plans(repo_root);
    let ready_ids: Vec<String> = match plan::load_tasks_from_disk(&plans) {
        Ok(cards) => {
            let by_id: BTreeMap<String, plan::TaskCard> =
                cards.iter().map(|c| (c.id.clone(), c.clone())).collect();
            cards
                .into_iter()
                .filter(|c| {
                    matches!(c.status.as_str(), "in_progress" | "ready" | "proposed")
                        && c.depends_on
                            .iter()
                            .all(|d| plan::is_dep_satisfied(d, &by_id))
                        && !claims.contains_key(&c.id)
                })
                .take(10)
                .map(|c| c.id)
                .collect()
        }
        Err(_) => Vec::new(),
    };

    let ready_display = if ready_ids.is_empty() {
        "none".to_string()
    } else {
        ready_ids.join(", ")
    };

    let mut lines = vec![format!(
        "[{label} session-start] branch={branch} | linked_worktree={linked_wt} | active_claims={} | ready_tasks={ready_display}",
        claims.len()
    )];
    for (tid, info) in claims.iter().take(10) {
        lines.push(format!(
            "  CLAIMED {tid}: agent={} worktree={} note={}",
            plan::agent_label(info.agent.as_deref()),
            info.worktree,
            startup_note(&info.note)
        ));
    }
    if claims.len() > 10 {
        lines.push(format!(
            "  {} additional claims omitted; use plan status.",
            claims.len() - 10
        ));
    }

    let out = session_start_output(host, lines.join("\n"));
    if let Ok(json) = serde_json::to_string(&out) {
        println!("{json}");
    }
    0
}

fn startup_note(note: &str) -> String {
    let flat = note.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let mut short: String = chars.by_ref().take(140).collect();
    if chars.next().is_some() {
        short.push_str("...");
    }
    short
}

fn session_start_output(host: HookHost, context: String) -> Value {
    if matches!(host, HookHost::Codex | HookHost::Claude) {
        serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "SessionStart",
                "additionalContext": context,
            }
        })
    } else {
        serde_json::to_value(SessionStartOutput {
            additional_context: context,
        })
        .expect("session context is serializable")
    }
}

pub fn cmd_commit_msg(repo_root: &Path, message_path: &Path) -> i32 {
    let config = match HarnessConfig::load(repo_root) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("ERROR: invalid .github/harness.toml configuration: {err}");
            return 1;
        }
    };
    let guardrails = &config.guardrails;
    if hooks_skipped(&config)
        || (guardrails.include_copilot_coauthor && guardrails.include_agent_coauthors)
    {
        return 0;
    }

    let message_path = if message_path.is_absolute() {
        message_path.to_path_buf()
    } else {
        repo_root.join(message_path)
    };
    let message = match fs::read(&message_path) {
        Ok(message) => message,
        Err(err) => {
            eprintln!(
                "ERROR: failed to read commit message {}: {err}",
                message_path.display()
            );
            return 1;
        }
    };
    let filtered = strip_disabled_coauthor_trailers(&message, guardrails);
    if filtered != message {
        if let Err(err) = fs::write(&message_path, &filtered) {
            eprintln!(
                "ERROR: failed to update commit message {}: {err}",
                message_path.display()
            );
            return 1;
        }
    }
    0
}

fn strip_disabled_coauthor_trailers(message: &[u8], guardrails: &GuardrailsConfig) -> Vec<u8> {
    let mut filtered = Vec::with_capacity(message.len());
    for line in message.split_inclusive(|byte| *byte == b'\n') {
        let line_content = line.strip_suffix(b"\n").unwrap_or(line);
        let line_content = line_content.strip_suffix(b"\r").unwrap_or(line_content);
        let disabled = (!guardrails.include_copilot_coauthor
            && is_copilot_coauthor_trailer(line_content))
            || (!guardrails.include_agent_coauthors && is_agent_coauthor_trailer(line_content));
        if !disabled {
            filtered.extend_from_slice(line);
        }
    }
    filtered
}

fn is_copilot_coauthor_trailer(line: &[u8]) -> bool {
    COPILOT_COAUTHOR_TRAILERS
        .iter()
        .any(|trailer| line == trailer.as_bytes())
}

/// Matches by email because agents put the model name in the display name,
/// for example `Claude <model>` or `aider (<model>)`.
fn is_agent_coauthor_trailer(line: &[u8]) -> bool {
    let Ok(line) = std::str::from_utf8(line) else {
        return false;
    };
    let Some((key, value)) = line.split_once(':') else {
        return false;
    };
    if !key.eq_ignore_ascii_case("co-authored-by") {
        return false;
    }
    let Some((_, email)) = value
        .trim_end()
        .strip_suffix('>')
        .and_then(|value| value.rsplit_once('<'))
    else {
        return false;
    };
    AGENT_COAUTHOR_EMAILS
        .iter()
        .any(|known| email.eq_ignore_ascii_case(known))
}

pub fn cmd_pre_tool_use(repo_root: &Path) -> i32 {
    cmd_pre_tool_use_for_host(repo_root, HookHost::Auto)
}

pub fn cmd_pre_tool_use_for_host(repo_root: &Path, host: HookHost) -> i32 {
    if env::var("AGENT_SKIP_HOOKS").as_deref() == Ok("1") {
        return 0;
    }
    let config = match HarnessConfig::load(repo_root) {
        Ok(cfg) => cfg,
        Err(err) => {
            let mut raw = String::new();
            let _ = io::stdin().read_to_string(&mut raw);
            print_pre_tool_use_decision(
                host,
                &raw,
                HookDecision::Deny(format!(
                    "Invalid .github/harness.toml configuration (fail-closed): {err}"
                )),
            );
            return 0;
        }
    };
    if hooks_skipped(&config) {
        return 0;
    }
    let mut raw = String::new();
    if io::stdin().read_to_string(&mut raw).is_err() || raw.trim().is_empty() {
        if host == HookHost::Codex {
            print_pre_tool_use_decision(
                host,
                &raw,
                HookDecision::Deny("Missing Codex hook input.".to_string()),
            );
        }
        return 0;
    }
    if host == HookHost::Codex {
        if let Err(reason) = validate_codex_payload(&raw) {
            print_pre_tool_use_decision(host, &raw, HookDecision::Deny(reason.to_string()));
            return 0;
        }
    }
    if let Some(decision) =
        evaluate_pre_tool_payload_for_host(&raw, host, &config, git_remote_allowed(&config))
    {
        print_pre_tool_use_decision(host, &raw, decision);
    }
    0
}

fn is_claude_hook_payload(raw_json: &str) -> bool {
    serde_json::from_str::<Value>(raw_json)
        .ok()
        .is_some_and(|payload| {
            payload.get("hook_event_name").and_then(Value::as_str) == Some("PreToolUse")
                && payload.get("tool_name").is_some()
                && payload.get("tool_input").is_some()
        })
}

fn pre_tool_use_output(host: HookHost, raw: &str, decision: HookDecision) -> Value {
    let (permission_decision, reason) = match decision {
        HookDecision::Deny(reason) => ("deny", reason),
        HookDecision::Ask(reason) if host == HookHost::Codex => (
            "deny",
            format!("Approval required. Codex PreToolUse does not support ask; obtain approval before retrying. {reason}"),
        ),
        HookDecision::Ask(reason) => ("ask", reason),
    };
    let nested = matches!(host, HookHost::Claude | HookHost::Codex)
        || (host == HookHost::Auto && is_claude_hook_payload(raw));
    if nested {
        serde_json::to_value(ClaudePreToolUseDecisionOutput {
            hook_specific_output: ClaudeHookSpecificOutput {
                hook_event_name: "PreToolUse",
                permission_decision,
                permission_decision_reason: reason,
            },
        })
        .expect("hook decision is serializable")
    } else {
        serde_json::to_value(PreToolUseDecisionOutput {
            permission_decision,
            permission_decision_reason: reason,
        })
        .expect("hook decision is serializable")
    }
}

fn print_pre_tool_use_decision(host: HookHost, raw: &str, decision: HookDecision) {
    println!("{}", pre_tool_use_output(host, raw, decision));
}

fn is_shell_tool(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "powershell"
            | "pwsh"
            | "bash"
            | "sh"
            | "cmd"
            | "run_in_terminal"
            | "terminal"
            | "shell"
            | "exec_command"
            | "functions.exec_command"
    )
}

fn validate_codex_payload(raw: &str) -> Result<(), &'static str> {
    let payload: Value = serde_json::from_str(raw).map_err(|_| "Invalid Codex hook JSON.")?;
    let obj = payload
        .as_object()
        .ok_or("Codex hook input must be an object.")?;
    let name = obj
        .get("tool_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .ok_or("Codex hook tool_name is missing.")?;
    if is_shell_tool(name) {
        let input = obj
            .get("tool_input")
            .and_then(Value::as_object)
            .ok_or("Codex shell hook tool_input must be an object.")?;
        if let (Some(command), Some(cmd)) = (input.get("command"), input.get("cmd")) {
            if command != cmd {
                return Err("Codex shell hook contains conflicting command fields.");
            }
        }
        input
            .get("command")
            .or_else(|| input.get("cmd"))
            .and_then(Value::as_str)
            .filter(|command| !command.trim().is_empty())
            .ok_or("Codex shell hook command is missing or invalid.")?;
    }
    Ok(())
}

pub fn evaluate_pre_tool_payload_for_host(
    raw: &str,
    host: HookHost,
    config: &HarnessConfig,
    allow_remote: bool,
) -> Option<HookDecision> {
    if host != HookHost::Codex {
        return evaluate_pre_tool_payload(raw, config, allow_remote);
    }
    if let Err(reason) = validate_codex_payload(raw) {
        return Some(HookDecision::Deny(reason.to_string()));
    }
    let payload: Value = serde_json::from_str(raw).ok()?;
    let input = &payload["tool_input"];
    let command = input.get("command").or_else(|| input.get("cmd"));
    // Do not let legacy fields shadow the canonical Codex command.
    let canonical = serde_json::json!({
        "tool_name": payload["tool_name"],
        "tool_input": {"command": command},
    })
    .to_string();
    evaluate_pre_tool_payload(&canonical, config, allow_remote)
}

pub fn evaluate_pre_tool_payload(
    raw_json: &str,
    config: &HarnessConfig,
    allow_remote: bool,
) -> Option<HookDecision> {
    let payload: Value = serde_json::from_str(raw_json).ok()?;
    let obj = payload.as_object()?;

    let tool_name = obj
        .get("toolName")
        .or_else(|| obj.get("tool_name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();

    if !tool_name.is_empty() {
        let is_shell = is_shell_tool(tool_name);
        if !is_shell {
            return None;
        }
    }

    let command = extract_command(obj)?;
    if !config.guardrails.interactive_approval {
        return check_shell_command(&command, config, allow_remote).map(HookDecision::Deny);
    }

    for rule in &config.guardrails.approval_rules {
        if let Err(err) = Regex::new(&rule.pattern) {
            return Some(HookDecision::Deny(format!(
                "Invalid approval_rules regex {:?} in .github/harness.toml: {err}",
                rule.pattern
            )));
        }
    }
    let mut hard_denials = config.clone();
    hard_denials.guardrails.approval_rules.clear();
    if let Some(reason) = check_shell_command(&command, &hard_denials, true) {
        return Some(HookDecision::Deny(reason));
    }
    check_shell_command(&command, config, allow_remote).map(|_| {
        HookDecision::Ask(
            "Review the complete command and its effects before approving.".to_string(),
        )
    })
}

fn extract_command(obj: &serde_json::Map<String, Value>) -> Option<String> {
    if let Some(raw_args) = obj
        .get("toolArgs")
        .or_else(|| obj.get("toolInput"))
        .or_else(|| obj.get("tool_input"))
    {
        match raw_args {
            Value::Object(map) => {
                if let Some(cmd) = map
                    .get("command")
                    .or_else(|| map.get("script"))
                    .or_else(|| map.get("cmd"))
                    .and_then(Value::as_str)
                {
                    return Some(cmd.to_string());
                }
            }
            Value::String(s) => {
                if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(s) {
                    if let Some(cmd) = map
                        .get("command")
                        .or_else(|| map.get("script"))
                        .or_else(|| map.get("cmd"))
                        .and_then(Value::as_str)
                    {
                        return Some(cmd.to_string());
                    }
                }
                return Some(s.clone());
            }
            _ => {}
        }
    }

    obj.get("command")
        .or_else(|| obj.get("script"))
        .or_else(|| obj.get("cmd"))
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

pub fn check_shell_command(
    command: &str,
    config: &HarnessConfig,
    allow_remote: bool,
) -> Option<String> {
    if command.trim().is_empty() {
        return None;
    }

    let approval_granted = env::var(&config.guardrails.approval_required_env)
        .ok()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty() && value != "1")
        .is_some_and(|approved| {
            let normalized_command = command.to_ascii_lowercase();
            approved.len() >= 8 && normalized_command.contains(&approved)
        });
    if !approval_granted {
        for rule in &config.guardrails.approval_rules {
            match Regex::new(&rule.pattern) {
                Ok(re) => {
                    if re.is_match(command) {
                        return Some(format!(
                            "{} Ask the user for explicit approval. Then set {} to a case-insensitive substring of this command that is at least 8 characters long.",
                            rule.reason, config.guardrails.approval_required_env
                        ));
                    }
                }
                Err(err) => {
                    return Some(format!(
                        "Invalid approval_rules regex {:?} in .github/harness.toml: {err}",
                        rule.pattern
                    ));
                }
            }
        }
    }

    let mut custom_compiled: Vec<(Regex, String)> = Vec::new();
    for rule in &config.guardrails.deny_rules {
        match Regex::new(&rule.pattern) {
            Ok(re) => custom_compiled.push((re, rule.reason.clone())),
            Err(err) => {
                return Some(format!(
                    "Invalid deny_rules regex {:?} in .github/harness.toml: {err}",
                    rule.pattern
                ));
            }
        }
    }
    for pat in &config.guardrails.deny_patterns {
        match Regex::new(pat) {
            Ok(re) => custom_compiled.push((
                re,
                format!("Command blocked by harness deny_patterns policy ({pat})."),
            )),
            Err(err) => {
                return Some(format!(
                    "Invalid deny_patterns regex {pat:?} in .github/harness.toml: {err}"
                ));
            }
        }
    }

    let stripped = strip_powershell_herestrings(command);
    for raw_seg in split_shell_segments(&stripped) {
        let seg = raw_seg.trim();
        if seg.is_empty() || seg.starts_with('#') {
            continue;
        }

        let tokens = peel_leading_wrappers(&shell_tokens(seg));
        if tokens.is_empty() {
            continue;
        }

        if let Some(proc_reason) = check_process_kill_tokens(&tokens) {
            return Some(proc_reason);
        }

        if let Some(git_reason) = check_git_tokens(&tokens, config, allow_remote) {
            return Some(git_reason);
        }

        let normalized_seg = tokens.join(" ");
        for (re, reason) in &custom_compiled {
            if re.is_match(seg) || re.is_match(&normalized_seg) {
                return Some(reason.clone());
            }
        }
    }
    None
}

fn peel_leading_wrappers(tokens: &[String]) -> Vec<String> {
    let mut idx = 0usize;
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        let lower = tok.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "&" | "."
                | "if"
                | "then"
                | "else"
                | "elif"
                | "fi"
                | "do"
                | "done"
                | "while"
                | "until"
                | "command"
                | "nohup"
                | "call"
                | "env"
        ) {
            idx += 1;
            continue;
        }
        if lower == "sudo" {
            idx += 1;
            while idx < tokens.len() && tokens[idx].starts_with('-') {
                let flag = tokens[idx].as_str();
                if matches!(
                    flag,
                    "-u" | "-g" | "-C" | "-D" | "-h" | "-p" | "-r" | "-t" | "-U"
                ) {
                    idx += 2;
                } else {
                    idx += 1;
                }
            }
            continue;
        }
        if tok.contains('=') && !tok.starts_with('-') && !tok.contains(['/', '\\']) {
            idx += 1;
            continue;
        }
        break;
    }
    tokens[idx..].to_vec()
}

fn exe_stem_lower(token: &str) -> String {
    let base = token.rsplit(['/', '\\']).next().unwrap_or(token);
    let lower = base.to_ascii_lowercase();
    lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".cmd"))
        .or_else(|| lower.strip_suffix(".bat"))
        .unwrap_or(&lower)
        .to_string()
}

fn check_process_kill_tokens(tokens: &[String]) -> Option<String> {
    let exe = exe_stem_lower(&tokens[0]);
    let args = &tokens[1..];
    match exe.as_str() {
        "stop-process" => {
            for arg in args {
                let lower = arg.to_ascii_lowercase();
                let flag = lower.split(':').next().unwrap_or(&lower);
                let is_name_alias = flag.starts_with("-n")
                    || (flag.starts_with("-p") && !"-passthru".starts_with(flag));
                if is_name_alias {
                    return Some(
                        "Name-based `Stop-Process -Name`/`-ProcessName` is forbidden; use `Stop-Process -Id <PID>`."
                            .to_string(),
                    );
                }
            }
        }
        "taskkill" => {
            for arg in args {
                let lower = arg.to_ascii_lowercase();
                if lower == "/im"
                    || lower == "-im"
                    || lower.starts_with("/im:")
                    || lower.starts_with("-im:")
                {
                    return Some(
                        "Name-based `taskkill /IM` is forbidden; terminate only a verified owned PID."
                            .to_string(),
                    );
                }
            }
        }
        "pkill" | "killall" => {
            return Some(
                "Name-based `pkill`/`killall` is forbidden; terminate only a verified owned PID."
                    .to_string(),
            );
        }
        _ => {}
    }
    None
}

fn check_git_tokens(
    tokens: &[String],
    config: &HarnessConfig,
    allow_remote: bool,
) -> Option<String> {
    if exe_stem_lower(&tokens[0]) != "git" {
        return None;
    }
    let mut idx = 1usize;

    // Skip global git options before subcommand.
    while idx < tokens.len() {
        let tok = tokens[idx].as_str();
        if matches!(
            tok,
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace"
        ) {
            idx += 2;
        } else if tok.starts_with('-') {
            idx += 1;
        } else {
            break;
        }
    }
    if idx >= tokens.len() {
        return None;
    }

    let subcmd = tokens[idx].as_str();
    let args = &tokens[idx + 1..];

    match subcmd {
        "push" | "fetch" if !allow_remote => {
            let env_hint = config.guardrails.allow_git_remote_env.trim();
            let env_label = if env_hint.is_empty() {
                "AGENT_ALLOW_GIT_REMOTE"
            } else {
                env_hint
            };
            return Some(format!(
                "`git {subcmd}` is disabled by harness policy (set {env_label}=1 only on explicit user instruction)."
            ));
        }
        "checkout" | "switch" => {
            if args.iter().any(|a| matches!(a.as_str(), "-h" | "--help")) {
                return None;
            }
            let pre_dash: Vec<&str> = args
                .iter()
                .take_while(|a| a.as_str() != "--")
                .map(String::as_str)
                .collect();

            if let Some(new_branch) = created_branch(&pre_dash) {
                if is_protected_branch(new_branch, &config.guardrails.protected_branches) {
                    return Some(format!(
                        "Creating or force-resetting protected branch `{new_branch}` is forbidden by harness policy."
                    ));
                }
            } else if pre_dash.iter().any(|a| is_force_switch_flag(a)) {
                for &r in pre_dash.iter().filter(|a| !a.starts_with('-')) {
                    if is_protected_branch(r, &config.guardrails.protected_branches) {
                        return Some(format!(
                            "Force-switching onto protected branch `{r}` is forbidden by harness policy because it discards local changes. Use a plain `git switch {r}`."
                        ));
                    }
                }
            }
        }
        "branch" => {
            let mutates = args.iter().any(|a| {
                matches!(
                    a.as_str(),
                    "-d" | "-D" | "--delete" | "-f" | "-F" | "--force" | "-m" | "-M" | "--move"
                )
            });
            if mutates {
                for a in args.iter().filter(|a| !a.starts_with('-')) {
                    if is_protected_branch(a, &config.guardrails.protected_branches) {
                        return Some(format!(
                            "Mutating or deleting protected branch `{a}` is forbidden by harness policy."
                        ));
                    }
                }
            }
        }
        "reset" => {
            for a in args.iter().take_while(|a| a.as_str() != "--") {
                if is_protected_branch(a, &config.guardrails.protected_branches) {
                    return Some(format!(
                        "Resetting involving protected branch `{a}` is forbidden by harness policy."
                    ));
                }
            }
        }
        _ => {}
    }
    None
}

/// Returns the branch that `git switch` or `git checkout` would create or reset.
fn created_branch<'a>(args: &[&'a str]) -> Option<&'a str> {
    for (index, &arg) in args.iter().enumerate() {
        if let Some(long) = arg.strip_prefix("--") {
            let (name, value) = match long.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (long, None),
            };
            if matches!(name, "create" | "force-create" | "orphan") {
                return value.or_else(|| args.get(index + 1).copied());
            }
        } else if let Some(short) = arg.strip_prefix('-') {
            if let Some(position) = short.find(['b', 'B', 'c', 'C']) {
                let attached = &short[position + 1..];
                return if attached.is_empty() {
                    args.get(index + 1).copied()
                } else {
                    Some(attached)
                };
            }
        }
    }
    None
}

fn is_force_switch_flag(arg: &str) -> bool {
    matches!(arg, "--force" | "--discard-changes")
        || (arg.starts_with('-') && !arg.starts_with("--") && arg.contains('f'))
}

fn is_protected_branch(candidate: &str, protected: &[String]) -> bool {
    let trimmed = candidate
        .strip_prefix("refs/heads/")
        .or_else(|| candidate.strip_prefix("origin/"))
        .unwrap_or(candidate);
    protected.iter().any(|p| p == trimmed || p == candidate)
}

fn strip_powershell_herestrings(input: &str) -> String {
    let normalized = input.replace("\r\n", "\n");
    let mut out = String::with_capacity(normalized.len());
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let trimmed_end = line.trim_end();
        let closer = if trimmed_end.ends_with("@'") {
            Some("'@")
        } else if trimmed_end.ends_with("@\"") {
            Some("\"@")
        } else {
            None
        };

        out.push_str(line);
        out.push('\n');
        i += 1;

        if let Some(end_marker) = closer {
            while i < lines.len() {
                if lines[i].trim_start().starts_with(end_marker) {
                    out.push_str(end_marker);
                    out.push('\n');
                    i += 1;
                    break;
                }
                i += 1;
            }
        }
    }
    out
}

fn split_shell_segments(input: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;

    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && in_double && i + 1 < chars.len() {
            current.push(c);
            current.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '\'' && !in_double {
            in_single = !in_single;
            current.push(c);
            i += 1;
            continue;
        }
        if c == '"' && !in_single {
            in_double = !in_double;
            current.push(c);
            i += 1;
            continue;
        }
        if !in_single && !in_double {
            if matches!(c, '\n' | ';' | '(' | ')' | '{' | '}') {
                segments.push(std::mem::take(&mut current));
                i += 1;
                continue;
            }
            if (c == '&' && i + 1 < chars.len() && chars[i + 1] == '&')
                || (c == '|' && i + 1 < chars.len() && chars[i + 1] == '|')
            {
                segments.push(std::mem::take(&mut current));
                i += 2;
                continue;
            }
            if c == '|' {
                segments.push(std::mem::take(&mut current));
                i += 1;
                continue;
            }
            if c == '&' {
                let prev = if i > 0 { Some(chars[i - 1]) } else { None };
                let is_redirect = matches!(prev, Some('>' | '<'))
                    || (i + 1 < chars.len()
                        && chars[i + 1].is_ascii_digit()
                        && matches!(prev, Some('>')));
                if !is_redirect && !current.trim().is_empty() {
                    segments.push(std::mem::take(&mut current));
                    i += 1;
                    continue;
                }
            }
        }
        current.push(c);
        i += 1;
    }
    if !current.trim().is_empty() {
        segments.push(current);
    }
    segments
}

fn shell_tokens(seg: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let chars: Vec<char> = seg.chars().collect();
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];
        if c == '\'' && !in_double {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if c == '"' && !in_single {
            in_double = !in_double;
            i += 1;
            continue;
        }
        if !in_single && !in_double && c.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            i += 1;
            continue;
        }
        cur.push(c);
        i += 1;
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

pub fn cmd_normalize_lf(repo_root: &Path, staged: bool) -> i32 {
    ensure_unix_hook_exec_bits(repo_root);
    let config = HarnessConfig::load(repo_root).unwrap_or_default();
    let candidates = if staged {
        match git::run_git(
            repo_root,
            &["diff", "--cached", "--name-only", "--diff-filter=ACM"],
        ) {
            Ok(out) => out
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            Err(e) => {
                eprintln!("ERROR: {e}");
                return 1;
            }
        }
    } else {
        match git::run_git(repo_root, &["status", "--porcelain", "-uall"]) {
            Ok(out) => out
                .lines()
                .filter_map(parse_porcelain_path)
                .collect::<Vec<_>>(),
            Err(e) => {
                eprintln!("ERROR: {e}");
                return 1;
            }
        }
    };

    let mut changed_rel = Vec::new();
    for rel in candidates {
        let rel_posix = rel.replace('\\', "/");
        let full = repo_root.join(rel_posix.replace('/', std::path::MAIN_SEPARATOR_STR));
        if staged {
            if !should_normalize_rel_ext(&rel_posix, &config.guardrails.skip_lf_prefixes) {
                continue;
            }
            if let Some(mode) = git::staged_file_mode(repo_root, &rel_posix) {
                if mode == "120000" {
                    continue;
                }
                let has_unstaged = git::has_unstaged_changes(repo_root, &rel_posix);
                let mut file_changed = false;
                let spec = format!(":{rel_posix}");
                if let Ok(staged_bytes) = git::run_git_bytes(repo_root, &["show", &spec]) {
                    if let Some(norm_staged) = normalize_bytes_to_lf(&staged_bytes) {
                        if let Err(e) =
                            git::update_index_blob(repo_root, &mode, &rel_posix, &norm_staged)
                        {
                            eprintln!("ERROR: {e}");
                            return 1;
                        }
                        file_changed = true;
                    }
                }
                if !has_unstaged && is_regular_non_symlink(&full) {
                    match normalize_file_to_lf(&full) {
                        Ok(true) => file_changed = true,
                        Ok(false) => {}
                        Err(e) => {
                            eprintln!("ERROR: {e}");
                            return 1;
                        }
                    }
                }
                if file_changed {
                    changed_rel.push(rel_posix);
                }
            }
        } else if should_normalize_path(&rel_posix, &full, &config.guardrails.skip_lf_prefixes) {
            match normalize_file_to_lf(&full) {
                Ok(true) => changed_rel.push(rel_posix),
                Ok(false) => {}
                Err(e) => {
                    eprintln!("ERROR: {e}");
                    return 1;
                }
            }
        }
    }

    if !changed_rel.is_empty() {
        println!(
            "Normalized CRLF -> LF in {} file(s): {}",
            changed_rel.len(),
            changed_rel.join(", ")
        );
    }
    0
}

fn parse_porcelain_path(line: &str) -> Option<String> {
    if line.len() <= 3 {
        return None;
    }
    let mut entry = line[3..].trim();
    if let Some((_, renamed)) = entry.split_once(" -> ") {
        entry = renamed.trim();
    }
    let unquoted = entry.trim_matches('"');
    if unquoted.is_empty() {
        None
    } else {
        Some(unquoted.to_string())
    }
}

fn is_regular_non_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_file() && !m.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(unix)]
fn ensure_unix_hook_exec_bits(repo_root: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let rels = [
        ".githooks/commit-msg",
        ".githooks/pre-commit",
        ".githooks/pre-push",
        ".githooks/post-merge",
        "scripts/fast-gates.sh",
        "scripts/new-ui-acceptance-bench.sh",
    ];
    for rel in rels {
        let p = repo_root.join(rel);
        if let Ok(meta) = fs::symlink_metadata(&p) {
            if meta.file_type().is_file() && !meta.file_type().is_symlink() {
                let mut perms = meta.permissions();
                let mode = perms.mode();
                if mode & 0o111 == 0 {
                    perms.set_mode(mode | 0o755);
                    let _ = fs::set_permissions(&p, perms);
                }
            }
        }
    }
}

#[cfg(not(unix))]
fn ensure_unix_hook_exec_bits(_repo_root: &Path) {}

fn should_normalize_rel_ext(rel_posix: &str, skip_prefixes: &[String]) -> bool {
    for prefix in skip_prefixes {
        let norm_prefix = prefix.replace('\\', "/");
        if !norm_prefix.is_empty() && rel_posix.starts_with(&norm_prefix) {
            return false;
        }
    }
    let ext = Path::new(rel_posix)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    !BINARY_OR_CRLF_SKIP_EXTS.contains(&ext.as_str())
}

fn should_normalize_path(rel_posix: &str, full_path: &Path, skip_prefixes: &[String]) -> bool {
    is_regular_non_symlink(full_path) && should_normalize_rel_ext(rel_posix, skip_prefixes)
}

fn normalize_bytes_to_lf(data: &[u8]) -> Option<Vec<u8>> {
    if !data.contains(&b'\r') {
        return None;
    }
    let probe_len = data.len().min(8_192);
    if data[..probe_len].contains(&0) {
        return None;
    }

    let mut normalized = Vec::with_capacity(data.len());
    let mut i = 0usize;
    while i < data.len() {
        if data[i] == b'\r' {
            normalized.push(b'\n');
            if i + 1 < data.len() && data[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
        } else {
            normalized.push(data[i]);
            i += 1;
        }
    }

    if normalized == data {
        None
    } else {
        Some(normalized)
    }
}

pub fn normalize_file_to_lf(path: &Path) -> Result<bool, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Ok(false);
    }
    let perms = meta.permissions();
    let data = fs::read(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let Some(normalized) = normalize_bytes_to_lf(&data) else {
        return Ok(false);
    };

    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("target");
    let tmp = path.with_file_name(format!(".{file_name}.{}.lf_tmp", std::process::id()));
    fs::write(&tmp, &normalized).map_err(|e| format!("failed to write {}: {e}", tmp.display()))?;
    let _ = fs::set_permissions(&tmp, perms);
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("failed to replace {}: {e}", path.display()));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ApprovalRuleConfig, DenyRuleConfig};

    #[test]
    fn custom_skip_hooks_environment_is_honored() {
        let mut cfg = HarnessConfig::default();
        cfg.guardrails.skip_hooks_env = "AGENT_TEST_SKIP_CODEX_HOOKS".to_string();
        std::env::set_var("AGENT_TEST_SKIP_CODEX_HOOKS", "1");

        assert!(hooks_skipped(&cfg));

        std::env::remove_var("AGENT_TEST_SKIP_CODEX_HOOKS");
    }

    #[test]
    fn codex_shell_aliases_and_cmd_arguments_are_guarded() {
        let cfg = HarnessConfig::default();
        for name in ["Bash", "exec_command", "functions.exec_command"] {
            for key in ["command", "cmd"] {
                let raw = serde_json::json!({"tool_name": name, "tool_input": {key: "git push origin feature/example"}}).to_string();
                assert!(matches!(
                    evaluate_pre_tool_payload(&raw, &cfg, false),
                    Some(HookDecision::Deny(_))
                ));
            }
        }
        let read = r#"{"tool_name":"Bash","tool_input":{"command":"git status --short"}}"#;
        assert!(evaluate_pre_tool_payload(read, &cfg, false).is_none());
        let non_shell = r#"{"tool_name":"mcp__files__read","tool_input":{"command":"git push"}}"#;
        assert!(evaluate_pre_tool_payload(non_shell, &cfg, false).is_none());
    }

    #[test]
    fn codex_canonical_command_cannot_be_shadowed_by_legacy_fields() {
        let cfg = HarnessConfig::default();
        for raw in [
            r#"{"tool_name":"Bash","toolName":"read_file","tool_input":{"command":"git push"}}"#,
            r#"{"tool_name":"Bash","toolArgs":{"command":"git status"},"tool_input":{"command":"git push"}}"#,
            r#"{"tool_name":"exec_command","tool_input":{"cmd":"git push","script":"git status"}}"#,
            r#"{"tool_name":"exec_command","tool_input":{"cmd":"git push","command":"git status"}}"#,
        ] {
            assert!(
                matches!(
                    evaluate_pre_tool_payload_for_host(raw, HookHost::Codex, &cfg, false),
                    Some(HookDecision::Deny(_))
                ),
                "accepted {raw}"
            );
        }
    }

    #[test]
    fn codex_deny_uses_the_documented_nested_envelope() {
        let output =
            pre_tool_use_output(HookHost::Codex, "{}", HookDecision::Deny("blocked".into()));
        assert_eq!(
            output,
            serde_json::json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": "blocked"}})
        );
    }

    #[test]
    fn codex_ask_is_denied_instead_of_failing_open() {
        let output = pre_tool_use_output(
            HookHost::Codex,
            "{}",
            HookDecision::Ask("review command".into()),
        );
        assert_eq!(output["hookSpecificOutput"]["permissionDecision"], "deny");
        assert!(output["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .contains("does not support ask"));
        let copilot = pre_tool_use_output(
            HookHost::Copilot,
            "{}",
            HookDecision::Ask("review command".into()),
        );
        assert_eq!(copilot["permissionDecision"], "ask");
        assert!(copilot.get("hookSpecificOutput").is_none());
    }

    #[test]
    fn explicit_host_does_not_guess_from_ambiguous_payload_fields() {
        let raw = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"git push"}}"#;
        let auto = pre_tool_use_output(HookHost::Auto, raw, HookDecision::Deny("blocked".into()));
        assert!(auto.get("hookSpecificOutput").is_some());
        let copilot =
            pre_tool_use_output(HookHost::Copilot, raw, HookDecision::Deny("blocked".into()));
        assert_eq!(copilot["permissionDecision"], "deny");
    }

    #[test]
    fn codex_rejects_malformed_hook_input() {
        for raw in [
            "",
            "not json",
            "[]",
            "{}",
            r#"{"tool_name":"Bash"}"#,
            r#"{"tool_name":"Bash","tool_input":{"command":42}}"#,
        ] {
            assert!(validate_codex_payload(raw).is_err(), "accepted {raw}");
        }
        for raw in [
            r#"{"tool_name":"Bash","tool_input":{"command":""}}"#,
            r#"{"tool_name":"Bash","tool_input":{"command":"   "}}"#,
            r#"{"tool_name":" Bash ","tool_input":{"command":42}}"#,
            r#"{"tool_name":"Bash","tool_input":"{\"command\":42}"}"#,
        ] {
            assert!(validate_codex_payload(raw).is_err(), "accepted {raw}");
        }
        assert!(validate_codex_payload(
            r#"{"tool_name":" Bash ","tool_input":{"command":"git status"}}"#
        )
        .is_ok());
        assert!(validate_codex_payload(
            r#"{"tool_name":"Bash","tool_input":{"command":"git status"}}"#
        )
        .is_ok());
    }

    #[test]
    fn startup_notes_are_bounded_and_do_not_add_context_lines() {
        assert_eq!(startup_note("first\nsecond\tthird"), "first second third");
        let note = "界".repeat(300);
        let short = startup_note(&note);
        assert_eq!(short.chars().count(), 143);
        assert!(short.ends_with("..."));
    }

    #[test]
    fn codex_session_context_is_nested_and_legacy_output_is_preserved() {
        let codex = session_start_output(HookHost::Codex, "ready_tasks=T-001".into());
        assert_eq!(codex["hookSpecificOutput"]["hookEventName"], "SessionStart");
        assert_eq!(
            codex["hookSpecificOutput"]["additionalContext"],
            "ready_tasks=T-001"
        );
        let legacy = session_start_output(HookHost::Auto, "ready_tasks=T-001".into());
        assert_eq!(
            legacy,
            serde_json::json!({"additionalContext":"ready_tasks=T-001"})
        );
    }

    #[test]
    fn interactive_approval_is_opt_in_and_keeps_hard_denials() {
        let mut cfg = HarnessConfig::default();
        let push =
            r#"{"toolName":"powershell","toolArgs":{"command":"git push origin feature/example"}}"#;
        assert!(matches!(
            evaluate_pre_tool_payload(push, &cfg, false),
            Some(HookDecision::Deny(_))
        ));

        cfg.guardrails.interactive_approval = true;
        assert!(matches!(
            evaluate_pre_tool_payload(push, &cfg, false),
            Some(HookDecision::Ask(_))
        ));
        let mixed = r#"{"toolName":"powershell","toolArgs":{"command":"git push origin feature/example; Stop-Process -Name cargo"}}"#;
        assert!(matches!(
            evaluate_pre_tool_payload(mixed, &cfg, false),
            Some(HookDecision::Deny(_))
        ));

        cfg.guardrails.approval_rules.push(ApprovalRuleConfig {
            pattern: "[".to_string(),
            reason: "Invalid rule".to_string(),
        });
        assert!(matches!(
            evaluate_pre_tool_payload(push, &cfg, false),
            Some(HookDecision::Deny(_))
        ));
    }

    #[test]
    fn interactive_approval_applies_to_configured_rules() {
        let mut cfg = HarnessConfig::default();
        cfg.guardrails.interactive_approval = true;
        cfg.guardrails.approval_required_env = "AGENT_CTL_TEST_INTERACTIVE_RULE".to_string();
        cfg.guardrails.approval_rules.push(ApprovalRuleConfig {
            pattern: "publish".to_string(),
            reason: "Publication requires approval.".to_string(),
        });
        let payload = r#"{"toolName":"bash","toolArgs":{"command":"publish release"}}"#;
        assert!(matches!(
            evaluate_pre_tool_payload(payload, &cfg, false),
            Some(HookDecision::Ask(_))
        ));
    }

    #[test]
    fn approval_guidance_matches_content_bound_environment_contract() {
        let mut cfg = HarnessConfig::default();
        cfg.guardrails.approval_required_env = "AGENT_CTL_TEST_APPROVAL_CONTENT_BOUND".to_string();
        cfg.guardrails.approval_rules.push(ApprovalRuleConfig {
            pattern: r"physical\s+action".to_string(),
            reason: "Physical action requires approval.".to_string(),
        });
        let command = "physical action: deploy production";

        std::env::set_var(&cfg.guardrails.approval_required_env, "1");
        let denial = check_shell_command(command, &cfg, false).unwrap();
        assert!(denial.contains("case-insensitive substring"));
        assert!(denial.contains("at least 8 characters"));

        std::env::set_var(&cfg.guardrails.approval_required_env, "PHYSICAL ACTION");
        assert!(check_shell_command(command, &cfg, false).is_none());

        std::env::set_var(
            &cfg.guardrails.approval_required_env,
            "different-approved-command",
        );
        assert!(check_shell_command(command, &cfg, false).is_some());

        std::env::remove_var(&cfg.guardrails.approval_required_env);
    }

    #[test]
    fn allows_explicit_stash_operations() {
        let cfg = HarnessConfig::default();
        for command in [
            "git stash",
            "git stash push -u -m agent-work",
            "git stash save agent-work",
            "git stash pop",
            "git stash apply",
            "git stash list",
            "git stash show -p",
            "git stash drop stash@{0}",
            "git stash clear",
            "git stash branch recovery",
        ] {
            assert!(
                check_shell_command(command, &cfg, false).is_none(),
                "expected `{command}` to be allowed"
            );
        }
    }

    #[test]
    fn blocks_named_process_kills() {
        let cfg = HarnessConfig::default();
        assert!(check_shell_command("Stop-Process -Name cargo", &cfg, false).is_some());
        assert!(check_shell_command("Stop-Process -Id 1234", &cfg, false).is_none());
        assert!(check_shell_command("taskkill /F /IM node.exe", &cfg, false).is_some());
    }

    #[test]
    fn blocks_protected_branches_and_iac_deny_rules_even_in_pipes() {
        let mut cfg = HarnessConfig::default();
        cfg.guardrails.deny_rules.push(DenyRuleConfig {
            pattern: r"(?i)^\s*(?:&\s*)?terraform(?:\.exe)?\s+destroy\b".to_string(),
            reason: "terraform destroy is blocked".to_string(),
        });

        for allowed in [
            "git switch main",
            "git checkout main",
            "git -C . switch master",
            "git switch -q main",
            "git switch -f feat/test",
        ] {
            assert!(
                check_shell_command(allowed, &cfg, false).is_none(),
                "{allowed}"
            );
        }
        for denied in [
            "git switch -f main",
            "git switch --discard-changes main",
            "git checkout --force master",
            "git checkout -qf main",
            "git switch -C main",
            "git switch -Cmain",
            "git switch --force-create=main feat/test",
            "git switch --orphan main",
            "git checkout -B main",
            "git branch -D main",
        ] {
            assert!(
                check_shell_command(denied, &cfg, false).is_some(),
                "{denied}"
            );
        }
        assert!(check_shell_command("git switch -c feat/test main", &cfg, false).is_none());
        assert!(check_shell_command("git branch -D master", &cfg, false).is_some());
        assert!(check_shell_command("echo yes | terraform destroy", &cfg, false).is_some());
        assert!(check_shell_command("git push origin feat/x", &cfg, false).is_some());
        assert!(check_shell_command("git push origin feat/x", &cfg, true).is_none());
    }

    #[test]
    fn ignores_herestring_body_false_positives() {
        let cfg = HarnessConfig::default();
        let cmd = "@'\nStop-Process -Name fake\ngit stash pop\n'@ | Set-Content notes.txt";
        assert!(check_shell_command(cmd, &cfg, false).is_none());
    }

    #[test]
    fn blocks_subshells_background_aliases_force_checkout_and_wrappers() {
        let mut cfg = HarnessConfig::default();
        cfg.guardrails.deny_rules.push(DenyRuleConfig {
            pattern: r"(?i)^\s*(?:[\w./\\:-]+[\\/])?(?:terraform|tofu)(?:\.exe)?\s+destroy\b"
                .to_string(),
            reason: "terraform destroy is blocked".to_string(),
        });

        assert!(check_shell_command("echo ok & git push origin main", &cfg, false).is_some());
        assert!(check_shell_command("(git push)", &cfg, false).is_some());
        assert!(check_shell_command(
            "if ($true) { Stop-Process -ProcessName explorer }",
            &cfg,
            false
        )
        .is_some());
        assert!(check_shell_command("Stop-Process -N notepad", &cfg, false).is_some());
        assert!(check_shell_command("Stop-Process -Id 42 -PassThru", &cfg, false).is_none());
        assert!(check_shell_command("git checkout -B main", &cfg, false).is_some());
        assert!(check_shell_command("git switch -C master", &cfg, false).is_some());
        assert!(check_shell_command("sudo /usr/bin/terraform destroy", &cfg, false).is_some());
    }

    fn coauthor_policy(copilot: bool, agents: bool) -> GuardrailsConfig {
        GuardrailsConfig {
            include_copilot_coauthor: copilot,
            include_agent_coauthors: agents,
            ..GuardrailsConfig::default()
        }
    }

    const AGENT_TRAILERS: &[&str] = &[
        "Co-Authored-By: Claude Model 1.2 <noreply@anthropic.com>",
        "Co-Authored-By: Claude Code <noreply@anthropic.com>",
        "Co-authored-by: Codex <noreply@openai.com>",
        "Co-authored-by: Cursor <cursoragent@cursor.com>",
        "Co-authored-by: aider (vendor/model) <aider@aider.chat>",
    ];

    #[test]
    fn strips_only_exact_copilot_trailers_and_preserves_line_endings() {
        for trailer in COPILOT_COAUTHOR_TRAILERS {
            let message = format!(
                "subject\r\n\r\n{trailer}\r\nCo-authored-by: Other Person <other@example.invalid>\r\n"
            )
            .into_bytes();
            let expected =
                b"subject\r\n\r\nCo-authored-by: Other Person <other@example.invalid>\r\n";

            assert_eq!(
                strip_disabled_coauthor_trailers(&message, &coauthor_policy(false, true)),
                expected
            );
            assert_eq!(
                strip_disabled_coauthor_trailers(&message, &coauthor_policy(true, false)),
                message
            );
        }
    }

    #[test]
    fn strips_known_agent_trailers_only_when_disabled() {
        for trailer in AGENT_TRAILERS {
            let message = format!("subject\n\n{trailer}\n").into_bytes();

            assert_eq!(
                strip_disabled_coauthor_trailers(&message, &coauthor_policy(true, false)),
                b"subject\n\n",
                "{trailer}"
            );
            assert_eq!(
                strip_disabled_coauthor_trailers(&message, &coauthor_policy(false, true)),
                message,
                "{trailer}"
            );
        }
    }

    #[test]
    fn leaves_people_and_non_trailer_lines_unchanged() {
        let copilot = COPILOT_COAUTHOR_TRAILERS[0];
        let message = format!(
            "subject\n\nMention noreply@anthropic.com in text\n {copilot}\nReviewed-by: Codex <noreply@openai.com>\nCo-authored-by: Claude Person <claude@example.invalid>\nCo-authored-by: Other Person <other@example.invalid>\n"
        )
        .into_bytes();

        assert_eq!(
            strip_disabled_coauthor_trailers(&message, &coauthor_policy(false, false)),
            message
        );
    }

    #[test]
    fn missing_agent_coauthor_setting_keeps_agent_trailers() {
        let config: HarnessConfig =
            toml::from_str("[guardrails]\ninclude_copilot_coauthor = false\n").unwrap();

        assert!(config.guardrails.include_agent_coauthors);
    }

    #[test]
    fn commit_msg_hook_obeys_the_repository_setting() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_TEMP_ID: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "agent-ctl-commit-msg-{}-{}",
            std::process::id(),
            NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let github = root.join(".github");
        fs::create_dir_all(&github).unwrap();
        let config_path = github.join("harness.toml");
        let message_path = root.join("COMMIT_EDITMSG");
        let original = format!("subject\n\n{}\n", COPILOT_COAUTHOR_TRAILERS[0]).into_bytes();

        fs::write(
            &config_path,
            "[guardrails]\ninclude_copilot_coauthor = false\n",
        )
        .unwrap();
        fs::write(&message_path, &original).unwrap();
        assert_eq!(cmd_commit_msg(&root, Path::new("COMMIT_EDITMSG")), 0);
        assert_eq!(fs::read(&message_path).unwrap(), b"subject\n\n");

        let non_utf8_message =
            b"subject \xe9\n\nCo-authored-by: Other Person <other@example.invalid>\n";
        fs::write(&message_path, non_utf8_message).unwrap();
        assert_eq!(cmd_commit_msg(&root, Path::new("COMMIT_EDITMSG")), 0);
        assert_eq!(fs::read(&message_path).unwrap(), non_utf8_message);

        fs::write(
            &config_path,
            "[guardrails]\ninclude_copilot_coauthor = true\n",
        )
        .unwrap();
        fs::write(&message_path, &original).unwrap();
        assert_eq!(cmd_commit_msg(&root, Path::new("COMMIT_EDITMSG")), 0);
        assert_eq!(fs::read(&message_path).unwrap(), original);

        fs::remove_dir_all(root).unwrap();
    }
}
