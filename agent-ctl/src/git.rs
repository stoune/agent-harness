use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

pub fn resolve_repo_root(start: &Path) -> PathBuf {
    let canonical = fs::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    let mut cur: &Path = &canonical;
    loop {
        if cur.join(".git").exists() {
            return strip_verbatim_prefix(cur);
        }
        match cur.parent() {
            Some(parent) if parent != cur => cur = parent,
            _ => return strip_verbatim_prefix(&canonical),
        }
    }
}

pub fn is_linked_worktree(repo_root: &Path) -> bool {
    repo_root.join(".git").is_file()
}

pub fn resolve_git_dir(repo_root: &Path) -> Option<PathBuf> {
    let dot_git = repo_root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git);
    }
    if dot_git.is_file() {
        let content = fs::read_to_string(&dot_git).ok()?;
        let line = content.lines().find(|l| l.starts_with("gitdir:"))?;
        let raw_target = line.trim_start_matches("gitdir:").trim();
        let p = PathBuf::from(raw_target);
        let resolved = if p.is_absolute() {
            p
        } else {
            repo_root.join(p)
        };
        return Some(clean_path(&resolved));
    }
    None
}

pub fn git_common_dir(repo_root: &Path) -> Result<PathBuf, String> {
    if let Some(git_dir) = resolve_git_dir(repo_root) {
        if !is_linked_worktree(repo_root) {
            return Ok(git_dir);
        }
        let commondir_file = git_dir.join("commondir");
        if commondir_file.is_file() {
            if let Ok(rel) = fs::read_to_string(&commondir_file) {
                let rel_trimmed = rel.trim();
                if !rel_trimmed.is_empty() {
                    let candidate = git_dir.join(rel_trimmed);
                    return Ok(clean_path(&candidate));
                }
            }
        }
    }

    let out = run_git(repo_root, &["rev-parse", "--git-common-dir"])?;
    let trimmed = out.trim();
    let p = PathBuf::from(trimmed);
    if p.is_absolute() {
        Ok(clean_path(&p))
    } else {
        Ok(clean_path(&repo_root.join(p)))
    }
}

pub fn current_branch(repo_root: &Path) -> String {
    if let Some(git_dir) = resolve_git_dir(repo_root) {
        let head_file = git_dir.join("HEAD");
        if let Ok(head) = fs::read_to_string(head_file) {
            let trimmed = head.trim();
            if let Some(rest) = trimmed.strip_prefix("ref: refs/heads/") {
                return rest.to_string();
            }
            if trimmed.len() >= 7 && !trimmed.starts_with("ref:") {
                return trimmed[..7].to_string();
            }
        }
    }
    run_git(repo_root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "HEAD".to_string())
}

pub fn run_git(repo_root: &Path, args: &[&str]) -> Result<String, String> {
    let bytes = run_git_bytes(repo_root, args)?;
    String::from_utf8(bytes)
        .map_err(|e| format!("non-UTF8 output from git {}: {e}", args.join(" ")))
}

pub fn run_git_bytes(repo_root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .arg("--no-pager")
        .args(args)
        .current_dir(repo_root)
        .output()
        .map_err(|e| format!("failed to execute git {}: {e}", args.join(" ")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "git {} exited with {}: {}",
            args.join(" "),
            output.status,
            stderr.trim()
        ));
    }
    Ok(output.stdout)
}

pub fn run_git_with_stdin(
    repo_root: &Path,
    args: &[&str],
    stdin_data: &[u8],
) -> Result<String, String> {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new("git")
        .arg("--no-pager")
        .args(args)
        .current_dir(repo_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn git {}: {e}", args.join(" ")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(stdin_data)
            .map_err(|e| format!("failed to write stdin to git {}: {e}", args.join(" ")))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed to wait on git {}: {e}", args.join(" ")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "git {} exited with {}: {}",
            args.join(" "),
            output.status,
            stderr.trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|e| format!("non-UTF8 output from git {}: {e}", args.join(" ")))
}

/// Explains why the shared Git directory cannot be written, or returns `None`
/// when it is writable. Git reports a read-only directory and a lost
/// compare-and-swap through the same command failure, so callers probe it.
pub fn common_dir_write_error(repo_root: &Path) -> Option<String> {
    let common_dir = git_common_dir(repo_root).ok()?;
    let probe = common_dir.join(format!("agent-ctl-write-probe-{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            None
        }
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem
            ) =>
        {
            Some(format!(
                "Git directory {} is read-only for this process: {error}. Claims are stored there. If an agent sandbox protects it, run this command outside the sandbox",
                common_dir.display()
            ))
        }
        Err(_) => None,
    }
}

pub fn has_unstaged_changes(repo_root: &Path, rel_posix: &str) -> bool {
    run_git(repo_root, &["diff", "--name-only", "--", rel_posix])
        .map(|out| !out.trim().is_empty())
        .unwrap_or(false)
}

pub fn staged_file_mode(repo_root: &Path, rel_posix: &str) -> Option<String> {
    let out = run_git(repo_root, &["ls-files", "--stage", "--", rel_posix]).ok()?;
    let first = out.lines().next()?.trim();
    let mode = first.split_whitespace().next()?;
    if mode.is_empty() {
        None
    } else {
        Some(mode.to_string())
    }
}

pub fn update_index_blob(
    repo_root: &Path,
    mode: &str,
    rel_posix: &str,
    content: &[u8],
) -> Result<(), String> {
    let sha_out = run_git_with_stdin(repo_root, &["hash-object", "-w", "--stdin"], content)?;
    let sha = sha_out.trim();
    if sha.is_empty() {
        return Err(format!(
            "git hash-object returned empty OID for {rel_posix}"
        ));
    }
    let cacheinfo = format!("{mode},{sha},{rel_posix}");
    run_git(repo_root, &["update-index", "--cacheinfo", &cacheinfo]).map(|_| ())
}

pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

pub fn clean_path(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return strip_verbatim_prefix(&canon);
    }
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    strip_verbatim_prefix(&out)
}

pub fn to_repo_posix(repo_root: &Path, full_path: &Path) -> Result<String, String> {
    let rel = full_path.strip_prefix(repo_root).map_err(|_| {
        format!(
            "path {} is outside repository root {}",
            full_path.display(),
            repo_root.display()
        )
    })?;
    Ok(path_to_posix(rel))
}

pub fn path_to_posix(path: &Path) -> String {
    let mut parts = Vec::new();
    for comp in path.components() {
        if let Component::Normal(os) = comp {
            parts.push(os.to_string_lossy().into_owned());
        }
    }
    parts.join("/")
}

pub fn relative_posix_link(from_dir: &Path, to_file: &Path) -> String {
    let from_clean = clean_path(from_dir);
    let to_clean = clean_path(to_file);
    let from_comps: Vec<_> = from_clean.components().collect();
    let to_comps: Vec<_> = to_clean.components().collect();

    let mut common = 0usize;
    while common < from_comps.len()
        && common < to_comps.len()
        && comps_eq_platform(&from_comps[common], &to_comps[common])
    {
        common += 1;
    }

    if common == 0 {
        return path_to_posix(&to_clean);
    }

    let mut segments: Vec<String> = Vec::new();
    for _ in common..from_comps.len() {
        segments.push("..".to_string());
    }
    for comp in &to_comps[common..] {
        if let Component::Normal(os) = comp {
            segments.push(os.to_string_lossy().into_owned());
        }
    }

    let joined = segments.join("/");
    if joined.starts_with("../") || joined.starts_with("./") {
        joined
    } else {
        format!("./{joined}")
    }
}

fn comps_eq_platform(a: &Component<'_>, b: &Component<'_>) -> bool {
    if cfg!(windows) {
        a.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy())
    } else {
        a == b
    }
}
