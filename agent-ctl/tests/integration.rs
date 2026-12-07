use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempRepo {
    path: PathBuf,
}

impl TempRepo {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-workspaces")
            .join(format!(
                "agent-ctl-test-{prefix}-{}-{id}",
                std::process::id()
            ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        run_git(&dir, &["init", "-b", "feat/test"]);
        run_git(&dir, &["config", "user.name", "Test Runner"]);
        run_git(&dir, &["config", "user.email", "test@example.invalid"]);
        Self { path: dir }
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_agent-ctl")
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .expect("git command");
    assert!(status.success(), "git {:?} failed", args);
}

fn test_email(local_part: &str, domain: &str) -> String {
    [local_part, "@", domain].concat()
}

fn run_ctl(dir: &Path, args: &[&str], stdin_data: Option<&str>) -> (i32, String, String) {
    run_ctl_with_env(dir, args, stdin_data, &[])
}

fn run_ctl_with_env(
    dir: &Path,
    args: &[&str],
    stdin_data: Option<&str>,
    environment: &[(&str, &str)],
) -> (i32, String, String) {
    let mut cmd = Command::new(bin_path());
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in environment {
        cmd.env(key, value);
    }
    let mut child = cmd.spawn().expect("spawn agent-ctl");
    if let Some(input) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes()).expect("write stdin");
        }
    }
    let output = child.wait_with_output().expect("wait agent-ctl");
    let code = output.status.code().unwrap_or(-1);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    (code, stdout, stderr)
}

#[test]
fn end_to_end_single_plan_sync_claims_and_session_start() {
    let repo = TempRepo::new("single");
    fs::create_dir_all(repo.path.join("docs").join("tasks")).unwrap();

    fs::write(
        repo.path.join("docs").join("roadmap.md"),
        "# Project Roadmap\n\n<!-- BEGIN GENERATED TASKS -->\n<!-- END GENERATED TASKS -->\n",
    )
    .unwrap();

    fs::write(
        repo.path.join("docs").join("tasks").join("T-001.md"),
        "---\nid: T-001\ntitle: Core setup\npriority: P0\nstatus: done\nupdated: 2026-11-28\nsummary: Setup repository harness\n---\n",
    )
    .unwrap();
    fs::write(
        repo.path.join("docs").join("tasks").join("T-002.md"),
        "---\nid: T-002\ntitle: Feature slice\npriority: P1\nstatus: ready\ndepends_on: [T-001]\nupdated: 2026-11-28\nsummary: Build module A | B\n---\n",
    )
    .unwrap();

    // Before sync, --check fails because table is empty.
    let (code, _, _) = run_ctl(&repo.path, &["plan", "sync", "--check"], None);
    assert_eq!(code, 1);

    // Sync updates roadmap.md, then --check and validate succeed.
    let (code, stdout, stderr) = run_ctl(&repo.path, &["plan", "sync"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("Updated docs/roadmap.md"));

    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "sync", "--check"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "validate"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    let roadmap = fs::read_to_string(repo.path.join("docs").join("roadmap.md")).unwrap();
    assert!(roadmap.contains("[`T-002`](./tasks/T-002.md)"));
    assert!(roadmap.contains("Build module A \\| B"));

    // Status --ready lists T-002 (since T-001 is done).
    let (code, stdout, _) = run_ctl(&repo.path, &["plan", "status", "--ready"], None);
    assert_eq!(code, 0);
    assert!(stdout.contains("T-002"));
    assert!(!stdout.contains("T-001"));

    // Claim, progress, session-start hook, and release.
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["plan", "claim", "T-002", "--note", "implementing slice"],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["plan", "progress", "T-002", "--check", "cargo test passed"],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");

    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "session-start"], None);
    assert_eq!(code, 0);
    assert!(stdout.contains("additionalContext"));
    assert!(stdout.contains("CLAIMED T-002"));

    let (code, _, _) = run_ctl(&repo.path, &["plan", "release", "T-002"], None);
    assert_eq!(code, 0);
}

#[test]
fn live_approval_privacy_and_lessons() {
    let repo = TempRepo::new("approval");
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::create_dir_all(repo.path.join("docs")).unwrap();
    fs::write(
        repo.path.join(".github").join("harness.toml"),
        r#"[project]
name = "approval-demo"
use_sharded_roadmap = false

[guardrails]
protected_branches = ["main"]
approval_required_env = "AGENT_APPROVED_LIVE_OPERATION"

[[guardrails.approval_rules]]
pattern = '(?i)\b(?:physical\s+action|live\s+deploy|git\s+push)\b'
reason = "Live operation requires explicit approval."
"#,
    )
    .unwrap();

    let live_payload = r#"{"toolName":"powershell","toolArgs":{"command":"physical action: press the reset button"}}"#;
    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(live_payload));
    assert_eq!(code, 0);
    assert!(stdout.contains("permissionDecision"));
    assert!(stdout.contains("Ask the user"));

    fs::write(
        repo.path.join("DRAFT.md"),
        "Local path: D:\\Users\\PrivateName\\repo\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1, "stdout: {stdout}");
    assert!(stderr.contains("PRIVATE-DATA"));

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "lesson",
            "add",
            "--symptom",
            "physical action was simulated",
            "--assumption",
            "the user is unavailable",
            "--check",
            "wait for explicit confirmation",
            "--test",
            "pre-tool-use approval test",
        ],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");
    let lessons = fs::read_to_string(repo.path.join("docs").join("lessons.md")).unwrap();
    assert!(lessons.contains("Wrong assumption: the user is unavailable"));

    let (code, stdout, _) = run_ctl(&repo.path, &["lesson", "list"], None);
    assert_eq!(code, 0);
    assert!(stdout.contains("Regression test"));
}

#[test]
fn multi_plan_pre_commit_from_index_and_iac_guardrails() {
    let repo = TempRepo::new("multi-iac");
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::create_dir_all(repo.path.join("docs").join("infra").join("tasks")).unwrap();

    fs::write(
        repo.path.join(".github").join("harness.toml"),
        r#"[project]
name = "infra-demo"
use_sharded_roadmap = true

[plans.infra]
index = "docs/infra/roadmap.md"
tasks_dir = "docs/infra/tasks"

[guardrails]
protected_branches = ["main", "release"]
deny_patterns = ['(?i)^\s*ansible-playbook\b[^\r\n]*?--tags\s+wipe\b']

[[guardrails.deny_rules]]
pattern = '(?i)^\s*(?:&\s*)?terraform(?:\.exe)?\s+destroy\b'
reason = "`terraform destroy` is blocked by IaC policy."

[[guardrails.deny_rules]]
pattern = '(?i)^\s*(?:&\s*)?terraform(?:\.exe)?\s+apply\b[^\r\n]*?-auto-approve\b'
reason = "`terraform apply -auto-approve` is blocked by IaC policy."
"#,
    )
    .unwrap();

    fs::write(
        repo.path.join("docs").join("infra").join("roadmap.md"),
        "# Infra Plan\n\n<!-- BEGIN GENERATED TASKS -->\n<!-- END GENERATED TASKS -->\n",
    )
    .unwrap();
    fs::write(
        repo.path
            .join("docs")
            .join("infra")
            .join("tasks")
            .join("INF-01.md"),
        "---\r\nid: INF-01\r\nplan: infra\r\ntitle: VPC module\r\npriority: P0\r\nstatus: ready\r\nupdated: 2026-11-28\r\nsummary: Provision base network\r\n---\r\n",
    )
    .unwrap();

    run_git(&repo.path, &["add", "."]);

    // Normalize staged CRLF -> LF and sync from Git index.
    let (code, stdout, stderr) = run_ctl(&repo.path, &["hook", "normalize-lf", "--staged"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("INF-01.md"));

    let card_bytes = fs::read(
        repo.path
            .join("docs")
            .join("infra")
            .join("tasks")
            .join("INF-01.md"),
    )
    .unwrap();
    assert!(!card_bytes.contains(&b'\r'));

    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "sync", "--from-index"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "sync", "--check"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    // Verify pre-tool-use blocks terraform destroy, auto-approve, deny_patterns, and Stop-Process -Name.
    let destroy_payload = r#"{"toolName":"powershell","toolArgs":{"command":"terraform destroy -target=module.vpc"}}"#;
    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(destroy_payload));
    assert_eq!(code, 0);
    assert!(stdout.contains(r#""permissionDecision":"deny""#));
    assert!(stdout.contains("terraform destroy"));

    let auto_payload = r#"{"toolName":"bash","toolInput":{"command":"terraform plan && terraform apply -auto-approve"}}"#;
    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(auto_payload));
    assert_eq!(code, 0);
    assert!(stdout.contains(r#""permissionDecision":"deny""#));

    let stop_payload =
        r#"{"toolName":"powershell","toolArgs":{"command":"Stop-Process -Name terraform"}}"#;
    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(stop_payload));
    assert_eq!(code, 0);
    assert!(stdout.contains("Stop-Process -Id"));

    let safe_payload =
        r#"{"toolName":"bash","toolArgs":{"command":"terraform fmt -check -recursive"}}"#;
    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(safe_payload));
    assert_eq!(code, 0);
    assert!(stdout.trim().is_empty());

    let claude_payload = r#"{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"terraform destroy"}}"#;
    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(claude_payload));
    assert_eq!(code, 0);
    assert!(stdout.contains(r#""hookEventName":"PreToolUse""#));
    assert!(stdout.contains(r#""permissionDecision":"deny""#));
    assert!(stdout.contains("terraform destroy"));
}

#[test]
fn preserves_partial_staging_unstaged_roadmap_and_validates_stitch_assets() {
    let repo = TempRepo::new("hardening");
    fs::create_dir_all(repo.path.join("docs").join("tasks")).unwrap();
    fs::create_dir_all(repo.path.join("src").join("nested")).unwrap();

    fs::write(
        repo.path.join("docs").join("roadmap.md"),
        "# Roadmap\n\nIntro line.\n\n<!-- BEGIN GENERATED TASKS -->\n<!-- END GENERATED TASKS -->\n",
    )
    .unwrap();
    fs::write(
        repo.path.join("docs").join("tasks").join("T-010.md"),
        "---\nid: T-010\ntitle: Initial slice\npriority: P1\nstatus: ready\nupdated: 2026-11-28\nsummary: Test partial staging\n---\n",
    )
    .unwrap();
    fs::write(repo.path.join("src").join("app.txt"), "line1\r\n").unwrap();
    run_git(&repo.path, &["add", "."]);

    // Add unstaged prose to docs/roadmap.md and unstaged line to src/app.txt.
    fs::write(
        repo.path.join("docs").join("roadmap.md"),
        "# Roadmap\n\nUNSTAGED_NOTE_PRESERVED\n\n<!-- BEGIN GENERATED TASKS -->\n<!-- END GENERATED TASKS -->\n",
    )
    .unwrap();
    fs::write(
        repo.path.join("src").join("app.txt"),
        "line1\r\nUNSTAGED_SECOND_LINE\r\n",
    )
    .unwrap();

    let (code, _, stderr) = run_ctl(&repo.path, &["hook", "normalize-lf", "--staged"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    // Verify staged src/app.txt does NOT contain UNSTAGED_SECOND_LINE and has LF.
    let staged_app = Command::new("git")
        .args(["show", ":src/app.txt"])
        .current_dir(&repo.path)
        .output()
        .unwrap();
    assert_eq!(staged_app.stdout, b"line1\n");

    // Verify sync --from-index updates staged table while keeping UNSTAGED_NOTE_PRESERVED in working tree.
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "sync", "--from-index"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    let wt_roadmap = fs::read_to_string(repo.path.join("docs").join("roadmap.md")).unwrap();
    assert!(wt_roadmap.contains("UNSTAGED_NOTE_PRESERVED"));
    assert!(wt_roadmap.contains("[`T-010`](./tasks/T-010.md)"));

    let staged_roadmap_out = Command::new("git")
        .args(["show", ":docs/roadmap.md"])
        .current_dir(&repo.path)
        .output()
        .unwrap();
    let staged_roadmap = String::from_utf8_lossy(&staged_roadmap_out.stdout);
    assert!(!staged_roadmap.contains("UNSTAGED_NOTE_PRESERVED"));
    assert!(staged_roadmap.contains("[`T-010`](./tasks/T-010.md)"));

    // Claim at root, update progress from nested subdirectory of same worktree.
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "claim", "T-010"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    let (code, _, stderr) = run_ctl(
        &repo.path.join("src").join("nested"),
        &["plan", "progress", "T-010", "--check", "sub-dir ok"],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");

    // Stitch extraction & SVG validation.
    let stitch_dir = repo.path.join("stitch-bundle");
    let stitch_out = repo.path.join("stitch-out");
    fs::create_dir_all(&stitch_dir).unwrap();
    fs::write(
        stitch_dir.join("icons.md"),
        "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"none\"><path d=\"M2 2h20v20H2z\"/></svg>\n```\n",
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "stitch",
            "extract",
            stitch_dir.to_str().unwrap(),
            "--out",
            stitch_out.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["stitch", "validate-svg", stitch_out.to_str().unwrap()],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");

    // Fail-closed on invalid .github/harness.toml.
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(repo.path.join(".github").join("harness.toml"), "broken = [").unwrap();
    let (code, stdout, _) = run_ctl(
        &repo.path,
        &["hook", "pre-tool-use"],
        Some(r#"{"toolName":"bash","toolArgs":{"command":"echo hi"}}"#),
    );
    assert_eq!(code, 0);
    assert!(stdout.contains(r#""permissionDecision":"deny""#));
}

#[test]
fn privacy_scan_respects_git_file_sets_and_container_home_paths() {
    let repo = TempRepo::new("privacy-files");
    fs::create_dir_all(repo.path.join(".devcontainer")).unwrap();
    fs::write(
        repo.path.join(".devcontainer").join("docker-compose.yml"),
        "volumes:\n  - /home/vscode/.gradle:/home/vscode/.gradle\n",
    )
    .unwrap();
    fs::write(repo.path.join(".gitignore"), "target/\n").unwrap();
    fs::create_dir_all(repo.path.join("target")).unwrap();
    fs::write(
        repo.path.join("target").join("generated.txt"),
        "Private path: D:\\Users\\BuildUser\\generated\n",
    )
    .unwrap();
    fs::write(
        repo.path.join("target").join("tracked.txt"),
        "Private path: D:\\Users\\TrackedBuildUser\\tracked\n",
    )
    .unwrap();
    fs::create_dir_all(repo.path.join("src")).unwrap();
    fs::write(
        repo.path.join("src").join("tracked.txt"),
        "Private path: D:\\Users\\ProjectUser\\source\n",
    )
    .unwrap();
    run_git(
        &repo.path,
        &["add", ".gitignore", ".devcontainer/docker-compose.yml"],
    );
    run_git(
        &repo.path,
        &["add", "-f", "src/tracked.txt", "target/tracked.txt"],
    );

    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("src/tracked.txt"));
    assert!(stderr.contains("target/tracked.txt"));
    assert!(!stderr.contains("target/generated.txt"));
    assert!(!stderr.contains(".devcontainer/docker-compose.yml"));

    let path_repo = TempRepo::new("privacy-container-home");
    fs::create_dir_all(path_repo.path.join(".devcontainer")).unwrap();
    let compose = path_repo
        .path
        .join(".devcontainer")
        .join("docker-compose.yml");
    fs::write(&compose, "cache: /home/vscode/.gradle\n").unwrap();
    let (code, _, stderr) = run_ctl(&path_repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    let alice_home = ["/home", "/", "alice", "/.gradle"].concat();
    fs::write(&compose, format!("cache: {alice_home}\n")).unwrap();
    let (code, _, stderr) = run_ctl(&path_repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("local absolute user path"));

    let placeholder_repo = TempRepo::new("privacy-placeholder-home");
    fs::write(
        placeholder_repo.path.join("GETTING_STARTED.md"),
        r"Config path: C:\Users\<YourUsername>\AppData\Local\Example\settings.json",
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&placeholder_repo.path, &["privacy", "scan"], None);
    assert_eq!(
        code, 0,
        "documented placeholder path should be ignored: {stderr}"
    );

    let placeholder_path = [
        "C:",
        "\\",
        "Users",
        "\\",
        "<YourUsername>\\AppData\\Local\\Example\\settings.json",
    ]
    .concat();
    let real_path = ["C:", "\\", "Users", "\\", "Alice\\AppData\\Local\\Example"].concat();
    fs::write(
        placeholder_repo.path.join("GETTING_STARTED.md"),
        format!("Config path: {placeholder_path}; real path: {real_path}"),
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&placeholder_repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("GETTING_STARTED.md:1: local absolute user path"));
}

#[test]
fn privacy_scan_reads_staged_blobs_and_detects_private_ipv4_only() {
    let repo = TempRepo::new("privacy-index");
    fs::create_dir_all(repo.path.join("src")).unwrap();
    let file = repo.path.join("src").join("network.txt");
    fs::write(&file, "Release 10.1.2 and date 2026.11.28\n").unwrap();
    run_git(&repo.path, &["add", "src/network.txt"]);

    let private_address = ["10", "20", "30", "40"].join(".");
    fs::write(&file, format!("Current address: {private_address}.\n")).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(
        code, 0,
        "staged content should be read from the index: {stderr}"
    );

    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("private-network address"));

    run_git(&repo.path, &["add", "src/network.txt"]);
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("private-network address"));

    let version_repo = TempRepo::new("privacy-version");
    fs::write(
        version_repo.path.join("VERSION.txt"),
        "Release 10.1.2.; date 2026.11.28.\n",
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&version_repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "version and date are not IPv4 addresses: {stderr}");

    let private_address = ["10", "1", "2", "3"].join(".");
    fs::write(
        version_repo.path.join("VERSION.txt"),
        format!("Build: {private_address}.\n"),
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&version_repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("private-network address"));

    fs::write(version_repo.path.join("INVALID.txt"), [0xff]).unwrap();
    run_git(&version_repo.path, &["add", "INVALID.txt"]);
    let (code, _, stderr) = run_ctl(&version_repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("not valid UTF-8 text"));
}

#[test]
fn privacy_scan_trusts_repository_local_identity() {
    let repo = TempRepo::new("privacy-local-identity");
    run_git(&repo.path, &["config", "user.name", "Repository Author"]);
    run_git(&repo.path, &["config", "user.email", "author@example.com"]);
    fs::write(repo.path.join("README.md"), "Safe staged content.\n").unwrap();
    run_git(&repo.path, &["add", "README.md"]);

    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(
        code, 0,
        "matching repository-local identity should not require approval: {stderr}"
    );
}

#[test]
fn privacy_scan_exempts_known_default_identity_without_local_config() {
    let repo = TempRepo::new("privacy-default-identity");
    run_git(&repo.path, &["config", "--local", "--unset", "user.name"]);
    run_git(&repo.path, &["config", "--local", "--unset", "user.email"]);
    fs::write(repo.path.join("README.md"), "Safe staged content.\n").unwrap();
    run_git(&repo.path, &["add", "README.md"]);

    let default_email = test_email("example", "example.invalid");
    let default_identity = [
        ("GIT_AUTHOR_NAME", "example"),
        ("GIT_AUTHOR_EMAIL", default_email.as_str()),
        ("GIT_COMMITTER_NAME", "example"),
        ("GIT_COMMITTER_EMAIL", default_email.as_str()),
    ];
    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &["privacy", "scan", "--staged"],
        None,
        &default_identity,
    );
    assert_eq!(
        code, 0,
        "known default identity should remain exempt: {stderr}"
    );
}

#[test]
fn privacy_scan_detects_force_added_env_and_requires_exact_identity_approval() {
    let repo = TempRepo::new("privacy-identity");
    let env_name = [".", "env"].concat();
    let token_content = ["TO", "KEN=placeholder\n"].concat();
    fs::write(repo.path.join(env_name), token_content).unwrap();
    run_git(&repo.path, &["add", "-f", ".env"]);
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains(".env: environment file"));

    run_git(&repo.path, &["rm", "--cached", ".env"]);
    fs::remove_file(repo.path.join(".env")).unwrap();
    run_git(&repo.path, &["config", "user.name", "Project Author"]);
    let configured_email = test_email("author", "example.com");
    run_git(
        &repo.path,
        &["config", "user.email", configured_email.as_str()],
    );
    fs::write(repo.path.join("README.md"), "Safe staged content.\n").unwrap();
    run_git(&repo.path, &["add", "README.md"]);

    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(
        code, 0,
        "matching repository-local identity should not require approval: {stderr}"
    );

    run_git(&repo.path, &["config", "--local", "--unset", "user.name"]);
    run_git(&repo.path, &["config", "--local", "--unset", "user.email"]);

    let author_email = test_email("override-author", "example.test");
    let committer_email = test_email("override-committer", "example.test");
    let identity_overrides = [
        ("GIT_AUTHOR_NAME", "Override Author"),
        ("GIT_AUTHOR_EMAIL", author_email.as_str()),
        ("GIT_COMMITTER_NAME", "Override Committer"),
        ("GIT_COMMITTER_EMAIL", committer_email.as_str()),
    ];
    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &["privacy", "scan", "--staged"],
        None,
        &identity_overrides,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("Git author and committer identities require review"));

    let effective_approval = format!(
        "Author: Override Author <{}>; Committer: Override Committer <{}>",
        author_email, committer_email
    );
    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &[
            "privacy",
            "scan",
            "--staged",
            "--approve-git-identities",
            &effective_approval,
        ],
        None,
        &identity_overrides,
    );
    assert_eq!(
        code, 0,
        "effective identity approval should match: {stderr}"
    );

    let mismatch_approval = format!(
        "Author: Different Author <{}>; Committer: Override Committer <{}>",
        author_email, committer_email
    );
    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &[
            "privacy",
            "scan",
            "--staged",
            "--approve-git-identities",
            &mismatch_approval,
        ],
        None,
        &identity_overrides,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("Git author and committer identities require review"));

    let configured_identity = format!(
        "Author: Project Author <{configured_email}>; Committer: Project Author <{configured_email}>"
    );
    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &[
            "privacy",
            "scan",
            "--staged",
            "--approve-git-identities",
            &configured_identity,
        ],
        None,
        &identity_overrides,
    );
    assert_eq!(
        code, 1,
        "static config approval must not match overrides: {stderr}"
    );

    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &[
            "privacy",
            "scan",
            "--staged",
            "--approve-git-identities",
            &effective_approval,
        ],
        None,
        &identity_overrides,
    );
    assert_eq!(
        code, 0,
        "effective identity approval should match: {stderr}"
    );

    fs::write(
        repo.path.join("README.md"),
        format!(
            "Private address: {}.\n",
            ["192", "168", "10", "1"].join(".")
        ),
    )
    .unwrap();
    run_git(&repo.path, &["add", "README.md"]);
    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &[
            "privacy",
            "scan",
            "--staged",
            "--approve-git-identities",
            &effective_approval,
        ],
        None,
        &identity_overrides,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("private-network address"));
}
