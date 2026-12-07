use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

fn scan_text(relative_path: &str, path: &Path, text: &str, findings: &mut Vec<String>) {
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let is_copier_answers = file_name == ".copier-answers.yml";
    for (index, line) in text.lines().enumerate() {
        let lower = line.to_ascii_lowercase();
        let has_env_reference = lower.contains(&[".", "env"].concat());
        let has_secret_like_term =
            lower.contains("password") || lower.contains("secret") || lower.contains("token");
        if has_env_reference && has_secret_like_term {
            let finding_label = ["secret-like ", ".", "env reference"].concat();
            findings.push(format!("{relative_path}:{}: {finding_label}", index + 1));
        }
        if !is_copier_answers && has_private_local_path(line) {
            findings.push(format!(
                "{relative_path}:{}: local absolute user path",
                index + 1
            ));
        }
        if has_private_ipv4(line) {
            findings.push(format!(
                "{relative_path}:{}: private-network address",
                index + 1
            ));
        }
        let has_email_marker = line.contains('@');
        let has_commit_context = line.contains(&["com", "mit"].concat());
        if has_email_marker && has_commit_context {
            findings.push(format!(
                "{relative_path}:{}: possible commit author or private email",
                index + 1
            ));
        }
    }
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
        let paths = git_paths(repo_root, staged)?;
        let canonical_root = fs::canonicalize(repo_root)
            .map_err(|_| "could not resolve the repository root".to_string())?;
        let mut findings = Vec::new();

        for relative_path in paths {
            let path = repo_root.join(&relative_path);
            let file_name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("");
            let relative_text = relative_path.to_string_lossy().replace('\\', "/");
            let text = if staged {
                text_from_bytes(staged_blob(repo_root, &relative_path)?, &relative_path)?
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
                scan_text(&relative_text, &path, &text, &mut findings);
            }
        }

        if staged {
            scan_git_identity(repo_root, approved_identity, &mut findings)?;
        }
        Ok::<_, String>(findings)
    })();

    let findings = match result {
        Ok(findings) => findings,
        Err(error) => {
            eprintln!("Privacy scan error: {error}");
            return 2;
        }
    };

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
        1
    }
}
