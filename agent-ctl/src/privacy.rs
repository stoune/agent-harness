use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use sha2::{Digest, Sha256};

const PRIVACY_CONFIG_PATH: &str = ".github/harness.toml";

#[derive(Clone)]
struct PrivacyException {
    path: String,
    rule: PrivacyRule,
    line_count: usize,
    sha256: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PrivacyRule {
    SecretLikeEnvReference,
    LocalAbsoluteUserPath,
    PrivateNetworkAddress,
    PossibleCommitAuthorOrPrivateEmail,
}

impl PrivacyRule {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "secret-like-env-reference" => Some(Self::SecretLikeEnvReference),
            "local-absolute-user-path" => Some(Self::LocalAbsoluteUserPath),
            "private-network-address" => Some(Self::PrivateNetworkAddress),
            "possible-commit-author-or-private-email" => {
                Some(Self::PossibleCommitAuthorOrPrivateEmail)
            }
            _ => None,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::SecretLikeEnvReference => "secret-like-env-reference",
            Self::LocalAbsoluteUserPath => "local-absolute-user-path",
            Self::PrivateNetworkAddress => "private-network-address",
            Self::PossibleCommitAuthorOrPrivateEmail => "possible-commit-author-or-private-email",
        }
    }
}

struct ExceptionSpan {
    rule: PrivacyRule,
    start: usize,
    end: usize,
}

fn git_output(repo_root: &Path, args: &[&str]) -> Result<Output, String> {
    Command::new("git")
        .args(args)
        .current_dir(repo_root)
        .output()
        .map_err(|_| format!("could not run git {}", args.join(" ")))
}

fn git_paths(repo_root: &Path, staged: bool) -> Result<Vec<PathBuf>, String> {
    let args = if staged {
        vec![
            "diff",
            "--cached",
            "--diff-filter=ACMRTUXB",
            "--name-only",
            "-z",
        ]
    } else {
        vec![
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ]
    };
    let output = git_output(repo_root, &args)?;
    if !output.status.success() {
        return Err(format!("git {} failed", args.join(" ")));
    }

    let paths = String::from_utf8(output.stdout)
        .map_err(|_| "git returned a path that is not valid UTF-8".to_string())?;
    Ok(paths
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect())
}

fn staged_blob(repo_root: &Path, relative_path: &Path) -> Result<Vec<u8>, String> {
    let path = relative_path.to_string_lossy().replace('\\', "/");
    let spec = format!(":./{path}");
    let output = git_output(repo_root, &["show", &spec])?;
    if !output.status.success() {
        return Err("could not read a staged file from the Git index".to_string());
    }
    Ok(output.stdout)
}

fn index_entry_mode(repo_root: &Path, relative_path: &str) -> Result<Option<String>, String> {
    let output = git_output(
        repo_root,
        &["ls-files", "--stage", "-z", "--", relative_path],
    )?;
    if !output.status.success() {
        return Err("could not inspect Git index entries".to_string());
    }
    let records = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|r| !r.is_empty());
    let mut mode = None;
    for record in records {
        let separator = record
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or_else(|| "could not parse Git index entry".to_string())?;
        if &record[separator + 1..] != relative_path.as_bytes() {
            continue;
        }
        let header = std::str::from_utf8(&record[..separator])
            .map_err(|_| "could not parse Git index entry".to_string())?;
        let mut fields = header.split_whitespace();
        let entry_mode = fields.next();
        let _object_id = fields.next();
        let stage = fields.next();
        if fields.next().is_some() || stage != Some("0") {
            return Err("Git index entry is unmerged".to_string());
        }
        let entry_mode = entry_mode.ok_or_else(|| "could not parse Git index entry".to_string())?;
        if mode.replace(entry_mode.to_string()).is_some() {
            return Err("Git index entry is unmerged".to_string());
        }
    }
    Ok(mode)
}

fn staged_config_bytes(repo_root: &Path) -> Result<Option<Vec<u8>>, String> {
    match index_entry_mode(repo_root, PRIVACY_CONFIG_PATH)? {
        None => Ok(None),
        Some(mode) if mode == "100644" || mode == "100755" => {
            staged_blob(repo_root, Path::new(PRIVACY_CONFIG_PATH)).map(Some)
        }
        Some(_) => Err("privacy configuration index entry must be a regular file".to_string()),
    }
}

fn staged_config_changed(repo_root: &Path) -> Result<bool, String> {
    let output = git_output(
        repo_root,
        &[
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--",
            PRIVACY_CONFIG_PATH,
        ],
    )?;
    if !output.status.success() {
        return Err("could not inspect staged privacy configuration changes".to_string());
    }
    Ok(!output.stdout.is_empty())
}

fn validate_exception_path(path: &str) -> bool {
    if path.is_empty()
        || path.contains('\\')
        || path.contains(['*', '?', '[', ']', '{', '}'])
        || path.chars().any(char::is_control)
        || Path::new(path).is_absolute()
        || path.starts_with('/')
    {
        return false;
    }
    let mut segments = path.split('/');
    let Some(first) = segments.next() else {
        return false;
    };
    if first.is_empty() || first == "." || first == ".." || first.contains(':') {
        return false;
    }
    segments.all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

fn parse_privacy_config(bytes: &[u8]) -> Result<Vec<PrivacyException>, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "privacy configuration is not valid UTF-8".to_string())?;
    let config: toml::Value =
        toml::from_str(text).map_err(|_| "privacy configuration is invalid TOML".to_string())?;
    let Some(privacy) = config.get("privacy") else {
        return Ok(Vec::new());
    };
    let table = privacy
        .as_table()
        .ok_or_else(|| "privacy configuration section must be a table".to_string())?;
    if table.keys().any(|key| key != "exceptions") {
        return Err("privacy configuration section has an unknown field".to_string());
    }
    let Some(exceptions) = table.get("exceptions") else {
        return Ok(Vec::new());
    };
    let exceptions = exceptions
        .as_array()
        .ok_or_else(|| "privacy exceptions must be an array of tables".to_string())?;
    let mut parsed = Vec::with_capacity(exceptions.len());
    for exception in exceptions {
        let fields = exception
            .as_table()
            .ok_or_else(|| "privacy exception must be a table".to_string())?;
        const REQUIRED_FIELDS: [&str; 5] = ["path", "rule", "line_count", "sha256", "reason"];
        if fields.len() != REQUIRED_FIELDS.len()
            || REQUIRED_FIELDS
                .iter()
                .any(|field| !fields.contains_key(*field))
        {
            return Err("privacy exception has missing or unknown fields".to_string());
        }
        let path = fields["path"]
            .as_str()
            .ok_or_else(|| "privacy exception path must be a string".to_string())?;
        if !validate_exception_path(path) {
            return Err("privacy exception path is invalid".to_string());
        }
        let rule_id = fields["rule"]
            .as_str()
            .ok_or_else(|| "privacy exception rule must be a string".to_string())?;
        let rule = PrivacyRule::parse(rule_id)
            .ok_or_else(|| "privacy exception rule is invalid".to_string())?;
        let line_count = fields["line_count"]
            .as_integer()
            .filter(|value| (1..=100).contains(value))
            .ok_or_else(|| "privacy exception line_count is invalid".to_string())?
            as usize;
        let sha256 = fields["sha256"]
            .as_str()
            .filter(|value| {
                value.len() == 64
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
            .ok_or_else(|| "privacy exception sha256 is invalid".to_string())?;
        let reason = fields["reason"]
            .as_str()
            .filter(|reason| !reason.trim().is_empty())
            .ok_or_else(|| "privacy exception reason is invalid".to_string())?;
        let _ = reason;
        parsed.push(PrivacyException {
            path: path.to_string(),
            rule,
            line_count,
            sha256: sha256.to_string(),
        });
    }
    Ok(parsed)
}

fn worktree_config_bytes(
    repo_root: &Path,
    canonical_root: &Path,
) -> Result<Option<Vec<u8>>, String> {
    let config_path = repo_root.join(PRIVACY_CONFIG_PATH);
    let metadata = match fs::symlink_metadata(&config_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("could not inspect privacy configuration".to_string()),
    };
    if !metadata.file_type().is_file() && !metadata.file_type().is_symlink() {
        return Err("privacy configuration is not a regular file".to_string());
    }
    let resolved = fs::canonicalize(&config_path)
        .map_err(|_| "could not resolve privacy configuration".to_string())?;
    if !resolved.starts_with(canonical_root) {
        return Err("privacy configuration resolves outside the repository".to_string());
    }
    fs::read(resolved)
        .map(Some)
        .map_err(|_| "could not read privacy configuration".to_string())
}

fn fingerprint(lines: &[&str]) -> String {
    let normalized = lines.join("\n");
    format!("{:x}", Sha256::digest(normalized.as_bytes()))
}

fn exception_spans(
    relative_path: &str,
    text: &str,
    exceptions: &[PrivacyException],
    findings: &mut Vec<String>,
) -> Vec<ExceptionSpan> {
    let matching_exceptions = exceptions
        .iter()
        .filter(|exception| exception.path == relative_path)
        .collect::<Vec<_>>();
    if matching_exceptions.is_empty() {
        return Vec::new();
    }
    let lines = text.lines().collect::<Vec<_>>();
    let mut spans = Vec::new();
    for exception in matching_exceptions {
        let mut matches = Vec::new();
        if exception.line_count <= lines.len() {
            for start in 0..=lines.len() - exception.line_count {
                let end = start + exception.line_count;
                if fingerprint(&lines[start..end]) == exception.sha256 {
                    matches.push((start, end));
                }
            }
        }
        if matches.len() == 1 {
            let (start, end) = matches[0];
            spans.push(ExceptionSpan {
                rule: exception.rule,
                start,
                end,
            });
        } else {
            let state = if matches.is_empty() {
                "has no matching window"
            } else {
                "matches multiple windows"
            };
            findings.push(format!(
                "privacy exception {relative_path} ({}): {state}",
                exception.rule.id()
            ));
        }
    }
    spans
}

fn is_environment_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|name| name == ".env" || name.starts_with(".env."))
}

fn is_text_file(path: &Path) -> bool {
    is_environment_file(path)
        || matches!(
            path.extension()
                .and_then(|value| value.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "md" | "txt"
                | "json"
                | "toml"
                | "yaml"
                | "yml"
                | "ini"
                | "cfg"
                | "conf"
                | "js"
                | "jsx"
                | "ts"
                | "tsx"
                | "py"
                | "rs"
                | "go"
                | "java"
                | "kt"
                | "kts"
                | "ps1"
                | "sh"
                | "bat"
                | "cmd"
                | "xml"
                | "html"
                | "css"
                | "cs"
                | "cpp"
                | "h"
        )
}

fn has_private_ipv4(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        let is_boundary =
            |byte: u8| !(byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.');
        if !bytes[index].is_ascii_digit() || (index > 0 && !is_boundary(bytes[index - 1])) {
            index += 1;
            continue;
        }

        let start = index;
        while index < bytes.len() && (bytes[index].is_ascii_digit() || bytes[index] == b'.') {
            index += 1;
        }
        if index < bytes.len() && !is_boundary(bytes[index]) {
            continue;
        }

        let mut candidate_bytes = &bytes[start..index];
        if candidate_bytes.ends_with(b".") {
            candidate_bytes = &candidate_bytes[..candidate_bytes.len() - 1];
        }
        let Ok(candidate) = std::str::from_utf8(candidate_bytes) else {
            continue;
        };
        let octets = candidate
            .split('.')
            .map(str::parse::<u8>)
            .collect::<Result<Vec<_>, _>>();
        let Ok(octets) = octets else {
            continue;
        };
        let [first, second, _, _] = octets.as_slice() else {
            continue;
        };
        if *first == 10
            || (*first == 172 && (16..=31).contains(second))
            || (*first == 192 && *second == 168)
        {
            return true;
        }
    }
    false
}

fn has_user_path(line: &str, marker: &str, exempt_user: &str) -> bool {
    let mut remainder = line;
    while let Some(index) = remainder.find(marker) {
        remainder = &remainder[index + marker.len()..];
        let user = remainder
            .split(|character: char| {
                character == '/' || character == '\\' || character.is_whitespace()
            })
            .next()
            .unwrap_or("");
        if !user.is_empty() && user != exempt_user {
            return true;
        }
        remainder = &remainder[user.len()..];
    }
    false
}

fn has_private_local_path(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let markers = [
        [":\\", "users\\"].concat(),
        [":/", "users/"].concat(),
        ["/", "users/"].concat(),
    ];
    for marker in markers {
        if has_user_path(&lower, &marker, "<yourusername>") {
            return true;
        }
    }
    let home_marker = ["/home", "/"].concat();
    has_user_path(&lower, &home_marker, "vscode")
}

fn annotation_content(line: &str) -> Option<(&str, bool)> {
    let line = line.trim();
    let (content, closed) = if let Some(content) = line.strip_prefix("<!--") {
        match content.trim().strip_suffix("-->") {
            Some(content) => (content.trim(), true),
            None => (content.trim(), false),
        }
    } else if let Some(content) = line.strip_prefix("/*") {
        match content.trim().strip_suffix("*/") {
            Some(content) => (content.trim(), true),
            None => (content.trim(), false),
        }
    } else {
        let content = ["#", "//", "--", ";"]
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix))
            .unwrap_or(line);
        (content.trim(), true)
    };
    content
        .starts_with("privacy-scan:")
        .then_some((content, closed))
}

fn ignored_regions(
    relative_path: &str,
    text: &str,
    findings: &mut Vec<String>,
) -> Vec<(usize, usize)> {
    let mut start = None;
    let mut regions = Vec::new();
    let mut invalid = false;
    for (index, line) in text.lines().enumerate() {
        let Some((annotation, closed)) = annotation_content(line) else {
            continue;
        };
        let start_reason = annotation.strip_prefix("privacy-scan: ignore-start -- ");
        let error = if !closed {
            Some("unterminated annotation comment")
        } else if let Some(reason) = start_reason {
            if reason.trim().is_empty() {
                Some("annotation requires a reason")
            } else if start.is_some() {
                Some("nested annotations are not allowed")
            } else {
                start = Some(index);
                None
            }
        } else if annotation == "privacy-scan: ignore-end" {
            if let Some(begin) = start.take() {
                regions.push((begin, index));
                None
            } else {
                Some("annotation end without a start")
            }
        } else {
            Some("malformed privacy annotation")
        };
        if let Some(error) = error {
            invalid = true;
            findings.push(format!("{relative_path}:{}: {error}", index + 1));
        }
    }
    if let Some(index) = start {
        invalid = true;
        findings.push(format!(
            "{relative_path}:{}: unclosed privacy annotation",
            index + 1
        ));
    }
    if invalid {
        regions.clear();
    }
    regions
}

fn scan_text(
    relative_path: &str,
    path: &Path,
    text: &str,
    exceptions: &[PrivacyException],
    findings: &mut Vec<String>,
) -> usize {
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let is_copier_answers = file_name == ".copier-answers.yml";
    let regions = ignored_regions(relative_path, text, findings);
    let exception_spans = exception_spans(relative_path, text, exceptions, findings);
    let mut regions = regions.iter().peekable();
    let mut suppressed = 0;
    for (index, line) in text.lines().enumerate() {
        while regions.peek().is_some_and(|(_, end)| index > *end) {
            regions.next();
        }
        if regions
            .peek()
            .is_some_and(|(start, end)| index > *start && index < *end)
        {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let has_env_reference = lower.contains(&[".", "env"].concat());
        let has_secret_like_term =
            lower.contains("password") || lower.contains("secret") || lower.contains("token");
        let checks = [
            (
                PrivacyRule::SecretLikeEnvReference,
                has_env_reference && has_secret_like_term,
                concat!("secret-like ", ".", "env reference"),
            ),
            (
                PrivacyRule::LocalAbsoluteUserPath,
                !is_copier_answers && has_private_local_path(line),
                "local absolute user path",
            ),
            (
                PrivacyRule::PrivateNetworkAddress,
                has_private_ipv4(line),
                "private-network address",
            ),
            (
                PrivacyRule::PossibleCommitAuthorOrPrivateEmail,
                line.contains('@') && line.contains(&["com", "mit"].concat()),
                "possible commit author or private email",
            ),
        ];
        for (rule, matched, label) in checks {
            if !matched {
                continue;
            }
            if exception_spans
                .iter()
                .any(|span| span.rule == rule && span.start <= index && index < span.end)
            {
                suppressed += 1;
                continue;
            }
            findings.push(format!(
                "{relative_path}:{}: {label} [{}]",
                index + 1,
                rule.id()
            ));
        }
    }
    suppressed
}

fn text_from_bytes(bytes: Vec<u8>, relative_path: &Path) -> Result<Option<String>, String> {
    if !is_text_file(relative_path) {
        return Ok(None);
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| format!("{} is not valid UTF-8 text", relative_path.display()))
}

fn worktree_text(
    repo_root: &Path,
    canonical_root: &Path,
    relative_path: &Path,
) -> Result<Option<String>, String> {
    let path = repo_root.join(relative_path);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(format!("could not inspect {}", relative_path.display())),
    };
    if !metadata.file_type().is_file() && !metadata.file_type().is_symlink() {
        return Ok(None);
    }

    let resolved_path = fs::canonicalize(&path)
        .map_err(|_| format!("could not resolve {}", relative_path.display()))?;
    if !resolved_path.starts_with(canonical_root) {
        return Ok(None);
    }
    if !is_text_file(relative_path) {
        return Ok(None);
    }
    let bytes = fs::read(&resolved_path)
        .map_err(|_| format!("could not read {}", relative_path.display()))?;
    text_from_bytes(bytes, relative_path)
}

fn effective_identity(repo_root: &Path, kind: &str) -> Result<(String, String), String> {
    let variable = format!("GIT_{kind}_IDENT");
    let output = git_output(repo_root, &["var", &variable])?;
    if !output.status.success() {
        return Err(format!("could not determine effective Git {kind} identity"));
    }

    let identity = String::from_utf8(output.stdout)
        .map_err(|_| format!("effective Git {kind} identity is not valid UTF-8"))?;
    let identity = identity.trim_end_matches(['\r', '\n']);
    let (identity, timezone) = identity
        .rsplit_once(' ')
        .ok_or_else(|| format!("could not parse effective Git {kind} identity"))?;
    if timezone.len() != 5
        || !matches!(timezone.as_bytes()[0], b'+' | b'-')
        || !timezone.as_bytes()[1..].iter().all(u8::is_ascii_digit)
    {
        return Err(format!("could not parse effective Git {kind} identity"));
    }
    let (name_and_email, timestamp) = identity
        .rsplit_once(' ')
        .ok_or_else(|| format!("could not parse effective Git {kind} identity"))?;
    if timestamp.parse::<i64>().is_err() {
        return Err(format!("could not parse effective Git {kind} identity"));
    }
    let email_start = name_and_email
        .rfind(" <")
        .ok_or_else(|| format!("could not parse effective Git {kind} identity"))?;
    let name = &name_and_email[..email_start];
    let email = name_and_email[email_start + 2..]
        .strip_suffix('>')
        .ok_or_else(|| format!("could not parse effective Git {kind} identity"))?;
    if name.is_empty() || email.is_empty() {
        return Err(format!("could not parse effective Git {kind} identity"));
    }
    Ok((name.to_string(), email.to_string()))
}

fn local_config_value(repo_root: &Path, key: &str) -> Result<Option<String>, String> {
    let output = git_output(repo_root, &["config", "--local", "--get", key])?;
    if output.status.success() {
        let value = String::from_utf8(output.stdout)
            .map_err(|_| format!("repository-local Git config `{key}` is not valid UTF-8"))?;
        let value = value.trim_end_matches(['\r', '\n']);
        return Ok((!value.is_empty()).then(|| value.to_string()));
    }
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    Err(format!(
        "could not read repository-local Git config `{key}`"
    ))
}

fn matches_repository_local_identity(
    repo_root: &Path,
    author_name: &str,
    author_email: &str,
    committer_name: &str,
    committer_email: &str,
) -> Result<bool, String> {
    let Some(local_name) = local_config_value(repo_root, "user.name")? else {
        return Ok(false);
    };
    let Some(local_email) = local_config_value(repo_root, "user.email")? else {
        return Ok(false);
    };
    Ok(author_name == local_name
        && author_email == local_email
        && committer_name == local_name
        && committer_email == local_email)
}

fn is_default_identity(name: &str, email: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let email = email.to_ascii_lowercase();
    matches!(
        (name.as_str(), email.as_str()),
        ("test runner", "test@example.invalid")
            | ("e2e runner", "e2e@example.invalid")
            | ("example", "example@example.invalid")
    )
}

fn scan_git_identity(
    repo_root: &Path,
    approved_identity: Option<&str>,
    findings: &mut Vec<String>,
) -> Result<(), String> {
    let (author_name, author_email) = effective_identity(repo_root, "AUTHOR")?;
    let (committer_name, committer_email) = effective_identity(repo_root, "COMMITTER")?;
    let identity = format!(
        "Author: {author_name} <{author_email}>; Committer: {committer_name} <{committer_email}>"
    );
    let matches_local = matches_repository_local_identity(
        repo_root,
        &author_name,
        &author_email,
        &committer_name,
        &committer_email,
    )?;
    if !matches_local
        && (!is_default_identity(&author_name, &author_email)
            || !is_default_identity(&committer_name, &committer_email))
        && approved_identity != Some(identity.as_str())
    {
        findings.push(
            "Git author and committer identities require review before publication".to_string(),
        );
    }
    Ok(())
}

pub fn privacy_scan(repo_root: &Path, staged: bool, approved_identity: Option<&str>) -> i32 {
    let result = (|| {
        let canonical_root = fs::canonicalize(repo_root)
            .map_err(|_| "could not resolve the repository root".to_string())?;
        let mut paths = git_paths(repo_root, staged)?;
        let config_bytes = if staged {
            staged_config_bytes(repo_root)?
        } else {
            worktree_config_bytes(repo_root, &canonical_root)?
        };
        let exceptions = config_bytes
            .as_deref()
            .map(parse_privacy_config)
            .transpose()?
            .unwrap_or_default();
        let mut target_text = std::collections::HashMap::<String, String>::new();
        let mut validated_target_paths = std::collections::HashSet::<String>::new();
        if !exceptions.is_empty() {
            if staged {
                if staged_config_changed(repo_root)? {
                    for exception in &exceptions {
                        if target_text.contains_key(&exception.path) {
                            continue;
                        }
                        let mode =
                            index_entry_mode(repo_root, &exception.path)?.ok_or_else(|| {
                                "privacy exception target is absent from the index".to_string()
                            })?;
                        if mode != "100644" && mode != "100755" {
                            return Err(
                                "privacy exception target index entry must be a regular file"
                                    .to_string(),
                            );
                        }
                        let bytes = staged_blob(repo_root, Path::new(&exception.path))?;
                        let text = text_from_bytes(bytes, Path::new(&exception.path))?.ok_or_else(
                            || "privacy exception target is not scannable text".to_string(),
                        )?;
                        validated_target_paths.insert(exception.path.clone());
                        target_text.insert(exception.path.clone(), text);
                        if !paths.iter().any(|path| path == Path::new(&exception.path)) {
                            paths.push(PathBuf::from(&exception.path));
                        }
                    }
                }
            } else {
                let normal_paths = paths
                    .iter()
                    .map(|path| path.to_string_lossy().replace('\\', "/"))
                    .collect::<std::collections::HashSet<_>>();
                for exception in &exceptions {
                    if !normal_paths.contains(&exception.path) {
                        return Err(
                            "privacy exception target is not in the worktree scan set".to_string()
                        );
                    }
                    if !target_text.contains_key(&exception.path) {
                        let text =
                            worktree_text(repo_root, &canonical_root, Path::new(&exception.path))?
                                .ok_or_else(|| {
                                    "privacy exception target is not scannable text".to_string()
                                })?;
                        target_text.insert(exception.path.clone(), text);
                    }
                }
            }
        }
        let mut findings = Vec::new();
        let mut suppression_count = 0;

        for relative_path in paths {
            let path = repo_root.join(&relative_path);
            let file_name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            let relative_text = relative_path.to_string_lossy().replace('\\', "/");
            let is_exception_target = exceptions
                .iter()
                .any(|exception| exception.path == relative_text);
            if staged && is_exception_target && !validated_target_paths.contains(&relative_text) {
                let mode = index_entry_mode(repo_root, &relative_text)?.ok_or_else(|| {
                    "privacy exception target is absent from the index".to_string()
                })?;
                if mode != "100644" && mode != "100755" {
                    return Err(
                        "privacy exception target index entry must be a regular file".to_string(),
                    );
                }
                validated_target_paths.insert(relative_text.clone());
            }
            let text = if let Some(text) = target_text.remove(&relative_text) {
                Some(text)
            } else if staged {
                let text =
                    text_from_bytes(staged_blob(repo_root, &relative_path)?, &relative_path)?;
                if is_exception_target && text.is_none() {
                    return Err("privacy exception target is not scannable text".to_string());
                }
                text
            } else {
                worktree_text(repo_root, &canonical_root, &relative_path)?
            };
            if file_name == ".env"
                || (file_name.starts_with(".env.")
                    && file_name != ".env.example"
                    && file_name != ".env.sample")
            {
                findings.push(format!(
                    "{relative_text}: environment file must not be committed"
                ));
            }
            if let Some(text) = text {
                suppression_count +=
                    scan_text(&relative_text, &path, &text, &exceptions, &mut findings);
            }
        }

        if staged {
            scan_git_identity(repo_root, approved_identity, &mut findings)?;
        }
        Ok::<_, String>((findings, suppression_count))
    })();

    let (findings, suppression_count) = match result {
        Ok(result) => result,
        Err(error) => {
            eprintln!("Privacy scan error: {error}");
            return 2;
        }
    };

    if suppression_count > 0 {
        println!("Privacy exceptions suppressed {suppression_count} finding(s).");
    }
    if findings.is_empty() {
        println!("Privacy pre-publish scan: no findings.");
        0
    } else {
        for finding in &findings {
            eprintln!("PRIVATE-DATA: {finding}");
        }
        eprintln!(
            "Privacy pre-publish scan failed: {} finding(s). Ask the user before publish or commit.",
            findings.len()
        );
        eprintln!("For reviewed false positives, see: agent-ctl privacy --help");
        1
    }
}
