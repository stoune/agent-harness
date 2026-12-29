use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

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
        // agent-ctl reports resolved paths, so a checkout opened through a junction or
        // symlink must use the same form in assertions.
        let dir = agent_ctl::git::clean_path(&dir);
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

fn run_git_with_input(dir: &Path, args: &[&str], input: &[u8]) -> String {
    let mut child = Command::new("git")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("git command");
    child
        .stdin
        .take()
        .expect("git stdin")
        .write_all(input)
        .expect("write git stdin");
    let output = child.wait_with_output().expect("wait for git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("git output is UTF-8")
        .trim()
        .to_string()
}

fn git_blob_oid(dir: &Path, bytes: &[u8]) -> String {
    run_git_with_input(dir, &["hash-object", "-w", "--stdin"], bytes)
}

fn test_email(local_part: &str, domain: &str) -> String {
    [local_part, "@", domain].concat()
}

fn sample_git_arguments() -> String {
    let at = "@";
    let operation = "commit";
    ["$gitArguments = ", at, "('", operation, "', '--help')"].concat()
}

fn test_fingerprint(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn write_privacy_exception(
    repo: &TempRepo,
    path: &str,
    rule: &str,
    line_count: usize,
    sha256: &str,
    reason: &str,
) {
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(
        repo.path.join(".github").join("harness.toml"),
        format!(
            "[[privacy.exceptions]]\npath = {path:?}\nrule = {rule:?}\nline_count = {line_count}\nsha256 = {sha256:?}\nreason = {reason:?}\n"
        ),
    )
    .unwrap();
}

fn run_ctl(dir: &Path, args: &[&str], stdin_data: Option<&str>) -> (i32, String, String) {
    run_ctl_with_env(dir, args, stdin_data, &[])
}

#[test]
fn decision_validate_reports_missing_journal() {
    let repo = TempRepo::new("decision-missing");
    let (code, _, stderr) = run_ctl(&repo.path, &["decision", "validate"], None);
    assert_ne!(code, 0, "missing journal must not validate");
    assert!(!stderr.trim().is_empty(), "failure must be explained");
    assert!(!repo.path.join("docs").exists());
}

#[test]
fn workflow_cli_validates_and_shows_without_changing_definition() {
    let repo = TempRepo::new("workflow");
    let file = repo.path.join("workflow.toml");
    let definition = "schema_version = 1\nid = \"review\"\nrevision = \"1\"\ninitial = \"draft\"\n[[states]]\nid = \"draft\"\nlabel = \"Draft\"\ncategory = \"pending\"\n[[states]]\nid = \"done\"\nlabel = \"Done\"\ncategory = \"done\"\n[[transitions]]\nfrom = \"draft\"\nto = \"done\"\nsteps = [\"Review\"]\n";
    fs::write(&file, definition).unwrap();
    for action in ["validate", "show"] {
        let (code, stdout, stderr) =
            run_ctl(&repo.path, &["workflow", action, "workflow.toml"], None);
        assert_eq!(code, 0, "{action} failed: {stderr}");
        assert!(stdout.contains(if action == "show" {
            "draft -> done"
        } else {
            "valid"
        }));
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), definition);
    fs::write(
        &file,
        definition.replace("to = \"done\"", "to = \"missing\""),
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["workflow", "show", "workflow.toml"], None);
    assert_ne!(code, 0);
    assert!(stderr.contains("unknown state"));
}

#[test]
fn workflow_cli_starts_and_executes_only_declared_transitions() {
    let repo = TempRepo::new("workflow-transition");
    let definition = "schema_version = 1\nid = \"review\"\nrevision = \"1\"\ninitial = \"draft\"\n[[states]]\nid = \"draft\"\nlabel = \"Draft\"\ncategory = \"pending\"\n[[states]]\nid = \"review\"\nlabel = \"Review\"\ncategory = \"active\"\n[[states]]\nid = \"done\"\nlabel = \"Done\"\ncategory = \"done\"\n[[transitions]]\nfrom = \"draft\"\nto = \"review\"\nsteps = [\"Ask for review.\"]\n[[transitions]]\nfrom = \"review\"\nto = \"done\"\n";
    fs::write(repo.path.join("workflow.toml"), definition).unwrap();
    let instance = "instance.toml";

    let (code, stdout, stderr) = run_ctl(
        &repo.path,
        &["workflow", "start", "workflow.toml", instance],
        None,
    );
    assert_eq!(code, 0, "start failed: {stderr}");
    assert!(stdout.contains("at state draft"));
    let original_instance = fs::read_to_string(repo.path.join(instance)).unwrap();

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["workflow", "start", "workflow.toml", instance],
        None,
    );
    assert_ne!(code, 0, "start must not overwrite an existing instance");
    assert!(stderr.contains("failed to create instance"));
    assert_eq!(
        fs::read_to_string(repo.path.join(instance)).unwrap(),
        original_instance
    );

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["workflow", "transition", "workflow.toml", instance, "done"],
        None,
    );
    assert_ne!(code, 0, "undeclared transition must fail");
    assert!(stderr.contains("transition draft -> done is not allowed"));

    let (code, stdout, stderr) = run_ctl(
        &repo.path,
        &["workflow", "status", "workflow.toml", instance],
        None,
    );
    assert_eq!(code, 0, "status failed: {stderr}");
    assert!(stdout.ends_with(": draft\n"));

    let (code, stdout, stderr) = run_ctl(
        &repo.path,
        &[
            "workflow",
            "transition",
            "workflow.toml",
            instance,
            "review",
        ],
        None,
    );
    assert_eq!(code, 0, "declared transition failed: {stderr}");
    assert!(stdout.contains("draft -> review"));

    let (code, stdout, stderr) = run_ctl(
        &repo.path,
        &["workflow", "status", "workflow.toml", instance],
        None,
    );
    assert_eq!(code, 0, "status failed: {stderr}");
    assert!(stdout.ends_with(": review\n"));

    fs::write(
        repo.path.join("workflow.toml"),
        definition.replace("label = \"Draft\"", "label = \"Updated draft\""),
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["workflow", "status", "workflow.toml", instance],
        None,
    );
    assert_ne!(code, 0, "changed definition must reject the old instance");
    assert!(stderr.contains("workflow definition changed"));
}

#[test]
fn repository_workflow_examples_validate_and_show() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for (name, expected) in [
        ("lite", "request -> micro"),
        ("standard", "technical_proposal -> task_breakdown"),
    ] {
        let path = format!("docs/workflows/{name}.toml");
        for action in ["validate", "show"] {
            let (code, stdout, stderr) = run_ctl(root, &["workflow", action, &path], None);
            assert_eq!(code, 0, "{name} {action} failed: {stderr}");
            if action == "show" {
                assert!(stdout.contains(expected), "{name} missing {expected}");
                assert!(stdout.contains("conditions and approvals are not enforced"));
            }
        }
    }
}

#[test]
fn decision_cli_migrates_reviews_and_adds_without_losing_content() {
    let repo = TempRepo::new("decision-migration");
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::create_dir_all(repo.path.join("docs")).unwrap();
    let journal = repo.path.join("docs").join("decisions.md");
    let original = "# Journal\n\nIntroduction.\n\n| Дата | Рішення | Чому обрано | Що відхилили |\n| --- | --- | --- | --- |\n| 2026-01-02 | Keep `x|y` | Причина | Альтернатива |\n\nFooter.\n";
    fs::write(&journal, original).unwrap();
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["decision", "migrate", "plan", "migration.toml"],
        None,
    );
    assert_eq!(code, 0, "plan failed: {stderr}");
    let (code, preview, stderr) = run_ctl(
        &repo.path,
        &["decision", "migrate", "preview", "migration.toml"],
        None,
    );
    assert_eq!(code, 0, "preview failed: {stderr}");
    let hash = preview
        .lines()
        .find_map(|line| line.strip_prefix("Plan SHA-256 (confirm this exact value on apply): "))
        .expect("preview confirmation hash");
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "decision",
            "migrate",
            "apply",
            "migration.toml",
            "--confirm",
            hash,
        ],
        None,
    );
    assert_eq!(code, 0, "apply failed: {stderr}");
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "decision",
            "add",
            "--title",
            "Next",
            "--rationale",
            "Why",
            "--rejected",
            "Else",
            "--status",
            "proposed",
        ],
        None,
    );
    assert_eq!(code, 0, "add failed: {stderr}");
    let (code, _, stderr) = run_ctl(&repo.path, &["decision", "validate"], None);
    assert_eq!(code, 0, "validate failed: {stderr}");
    let result = fs::read_to_string(journal).unwrap();
    assert!(result.starts_with("# Journal\n\nIntroduction.\n\n"));
    assert!(result.contains("| D-001 | 2026-01-02 | unknown | Keep `x\\|y` |"));
    assert!(result.contains("| D-002 |"));
    assert!(result.ends_with("\n\nFooter.\n"));
    let backup = repo.path.join("docs").join(format!(
        "decisions.md.migration-backup-{}.md",
        test_fingerprint(original)
    ));
    assert_eq!(fs::read_to_string(backup).unwrap(), original);
}

fn write_archive_card(repo: &TempRepo, id: &str, plan: Option<&str>) {
    let archive_dir = repo.path.join("docs").join("archive").join("tasks");
    fs::create_dir_all(&archive_dir).unwrap();
    let plan_line = plan
        .map(|plan| format!("plan: {plan}\n"))
        .unwrap_or_default();
    fs::write(
        archive_dir.join(format!("{id}.md")),
        format!(
            "---\nid: {id}\n{plan_line}title: Archived task\npriority: P1\nstatus: done\nupdated: 2026-11-28\nsummary: Archived task\n---\n"
        ),
    )
    .unwrap();
}

#[test]
fn privacy_help_explains_exceptions_without_a_repository() {
    let dir = std::env::temp_dir().join(format!(
        "agent-ctl-privacy-help-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    for args in [
        &["privacy", "--help"][..],
        &["privacy", "scan", "--help"][..],
    ] {
        let (code, stdout, stderr) = run_ctl(&dir, args, None);
        assert_eq!(code, 0, "stderr: {stderr}");
        for expected in [
            "privacy-scan: ignore-start --",
            "privacy-scan: ignore-end",
            "[[privacy.exceptions]]",
            "secret-like-env-reference",
            "local-absolute-user-path",
            "private-network-address",
            "possible-commit-author-or-private-email",
            "joined with LF and no final LF",
            "exactly once",
            "--staged",
        ] {
            assert!(stdout.contains(expected), "missing {expected}");
        }
    }
    fs::remove_dir(&dir).unwrap();
}

fn snapshot_tree(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    fn visit(root: &Path, current: &Path, snapshot: &mut Vec<(PathBuf, Option<Vec<u8>>)>) {
        let mut entries: Vec<_> = fs::read_dir(current).unwrap().map(Result::unwrap).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap().to_path_buf();
            let file_type = entry.file_type().unwrap();
            if file_type.is_dir() {
                snapshot.push((relative, None));
                visit(root, &path, snapshot);
            } else if file_type.is_file() {
                snapshot.push((relative, Some(fs::read(path).unwrap())));
            } else {
                snapshot.push((relative, None));
            }
        }
    }

    let mut snapshot = Vec::new();
    visit(root, root, &mut snapshot);
    snapshot
}

fn seed_help_workspace(dir: &Path, invalid_config: bool) {
    fs::create_dir_all(dir.join("docs")).unwrap();
    fs::write(dir.join("docs").join("lessons.md"), [0xff, 0xfe]).unwrap();
    let trailer = [
        "Co-authored-by: Copilot <223556219+Copilot",
        "@",
        "users.noreply.github.com>",
    ]
    .concat();
    fs::write(dir.join("--help"), format!("Commit summary\n\n{trailer}\n")).unwrap();
    if invalid_config {
        fs::create_dir_all(dir.join(".github")).unwrap();
        fs::write(dir.join(".github").join("harness.toml"), "not = [valid").unwrap();
    }
}

fn assert_help(dir: &Path, command: &[&str], flag: &str, expected: &[&str]) {
    let mut args = command.to_vec();
    args.push(flag);
    let (code, stdout, stderr) = run_ctl(dir, &args, None);
    assert_eq!(
        code, 0,
        "{command:?} {flag} failed\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    let output = format!("{stdout}\n{stderr}").to_lowercase();
    assert!(output.contains("usage"), "{command:?} {flag}: {output}");
    for token in expected {
        assert!(
            output.contains(&token.to_lowercase()),
            "{command:?} {flag} help is missing {token:?}:\n{output}"
        );
    }
}

fn assert_root_help_is_navigational(dir: &Path, flag: &str) {
    let (code, stdout, stderr) = run_ctl(dir, &[flag], None);
    assert_eq!(code, 0, "root {flag} failed: {stderr}");
    let output = format!("{stdout}\n{stderr}").to_lowercase();
    let groups = [
        "plan", "decision", "workflow", "hook", "privacy", "lesson", "stitch",
    ];
    for group in groups {
        assert!(
            output.contains(group),
            "root help is missing {group}:\n{output}"
        );
    }
    assert!(
        output.contains("agent-ctl group --help"),
        "root help must explain how to open group help:\n{output}"
    );
}

fn assert_help_contract(dir: &Path) {
    assert_root_help_is_navigational(dir, "-h");
    assert_root_help_is_navigational(dir, "--help");

    let group_cases: &[(&[&str], &[&str])] = &[
        (&["board"], &["board", "snapshot", "serve"]),
        (
            &["plan"],
            &[
                "plan",
                "new",
                "status",
                "claim limits",
                "do not prevent file writes",
                "not a strict lease",
                "by worktrees in this clone",
                "migration and recovery",
                "stop all old writers",
                "old binaries ignore refs",
                "expected old oid",
            ],
        ),
        (
            &["decision"],
            &["decision", "init", "add", "validate", "migrate"],
        ),
        (&["hook"], &["hook", "session-start", "pre-tool-use"]),
        (&["privacy"], &["privacy", "scan", "--staged"]),
        (&["lesson"], &["lesson", "list", "add"]),
        (&["stitch"], &["stitch", "extract", "validate-svg"]),
    ];
    let command_cases: &[(&[&str], &[&str])] = &[
        (&["board", "snapshot"], &["board", "snapshot", "--json"]),
        (
            &["board", "serve"],
            &["board", "serve", "--port", "--no-open"],
        ),
        (&["plan", "new"], &["plan", "new", "--priority"]),
        (&["plan", "status"], &["plan", "status", "--ready"]),
        (&["plan", "claim"], &["plan", "claim", "--ttl-minutes"]),
        (&["plan", "progress"], &["plan", "progress", "--check"]),
        (&["plan", "release"], &["plan", "release", "--force"]),
        (&["plan", "validate"], &["plan", "validate"]),
        (&["plan", "sync"], &["plan", "sync", "--from-index"]),
        (
            &["decision", "init"],
            &["decision", "init", "--confirm-no-previous-ids"],
        ),
        (&["decision", "validate"], &["decision", "validate"]),
        (&["decision", "add"], &["decision", "add", "--title"]),
        (
            &["decision", "migrate"],
            &["decision", "migrate", "preview", "--confirm"],
        ),
        (
            &["hook", "session-start"],
            &["hook", "session-start", "--host"],
        ),
        (
            &["hook", "pre-tool-use"],
            &["hook", "pre-tool-use", "--host"],
        ),
        (
            &["hook", "commit-msg"],
            &["hook", "commit-msg", "<MESSAGE_FILE>"],
        ),
        (
            &["hook", "normalize-lf"],
            &["hook", "normalize-lf", "--worktree"],
        ),
        (&["privacy", "scan"], &["privacy", "scan", "--staged"]),
        (&["lesson", "list"], &["lesson", "list", "docs/lessons.md"]),
        (&["lesson", "add"], &["lesson", "add", "--symptom"]),
        (&["stitch", "extract"], &["stitch", "extract", "--out"]),
        (
            &["stitch", "validate-svg"],
            &["stitch", "validate-svg", "<SVG_FILE_OR_DIR>"],
        ),
        (
            &["stitch", "ui-bench"],
            &["stitch", "ui-bench", "--candidate"],
        ),
    ];

    for (command, expected) in group_cases.iter().chain(command_cases) {
        for flag in ["-h", "--help"] {
            assert_help(dir, command, flag, expected);
        }
    }

    let options_before_help: &[(&[&str], &[&str])] = &[
        (
            &["board", "serve", "--port", "0", "--no-open"],
            &["board", "serve", "--port"],
        ),
        (
            &["plan", "status", "--plan", "demo", "--ready"],
            &["plan", "status", "--ready"],
        ),
        (
            &["hook", "session-start", "--host", "copilot"],
            &["hook", "session-start", "--host"],
        ),
        (
            &["privacy", "scan", "--staged"],
            &["privacy", "scan", "--staged"],
        ),
        (
            &[
                "lesson",
                "add",
                "--symptom",
                "symptom",
                "--assumption",
                "assumption",
                "--check",
                "check",
                "--test",
                "test",
            ],
            &["lesson", "add", "--symptom"],
        ),
        (
            &[
                "stitch",
                "ui-bench",
                "--reference",
                "reference.png",
                "--candidate",
                "candidate.png",
                "--out",
                "report.html",
            ],
            &["stitch", "ui-bench", "--candidate"],
        ),
    ];
    for (command, expected) in options_before_help {
        for flag in ["-h", "--help"] {
            assert_help(dir, command, flag, expected);
        }
    }
}

#[test]
fn all_help_is_navigational_and_side_effect_free_in_and_outside_repositories() {
    let outside_repo = std::env::temp_dir().join(format!(
        "agent-ctl-help-outside-repo-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&outside_repo).unwrap();
    seed_help_workspace(&outside_repo, false);
    let outside_before = snapshot_tree(&outside_repo);
    assert_help_contract(&outside_repo);
    assert_eq!(snapshot_tree(&outside_repo), outside_before);
    fs::remove_dir_all(&outside_repo).unwrap();

    let repo = TempRepo::new("invalid-config-help");
    seed_help_workspace(&repo.path, true);
    let repo_before = snapshot_tree(&repo.path);
    assert_help_contract(&repo.path);
    assert_eq!(snapshot_tree(&repo.path), repo_before);
}

#[test]
fn lesson_add_treats_help_as_a_preceding_option_value() {
    let repo = TempRepo::new("lesson-help-value");
    let (code, stdout, stderr) = run_ctl(
        &repo.path,
        &[
            "lesson",
            "add",
            "--symptom",
            "--help",
            "--assumption",
            "a valid assumption",
            "--check",
            "a valid check",
            "--test",
            "a valid regression test",
        ],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("Recorded lesson"), "stdout: {stdout}");

    let lessons = fs::read_to_string(repo.path.join("docs").join("lessons.md")).unwrap();
    assert!(lessons.contains("- Symptom: --help"));
    assert!(lessons.contains("- Wrong assumption: a valid assumption"));
    assert!(lessons.contains("- Required check: a valid check"));
    assert!(lessons.contains("- Regression test: a valid regression test"));
}

#[test]
fn privacy_findings_identify_rules_and_point_to_help() {
    let repo = TempRepo::new("privacy-help-findings");
    let sample = sample_git_arguments();
    let address = ["10", "20", "30", "40"].join(".");
    let local_path = ["D:", "\\", "Users", "\\", "FixtureUser\\repo"].concat();
    let env_line = [".", "env", " secret value"].concat();
    fs::write(
        repo.path.join("example.txt"),
        format!("{sample}\nEndpoint {address}\nPath {local_path}\n{env_line}\n"),
    )
    .unwrap();
    run_git(&repo.path, &["add", "example.txt"]);

    for args in [
        &["privacy", "scan"][..],
        &["privacy", "scan", "--staged"][..],
    ] {
        let (code, _, stderr) = run_ctl(&repo.path, args, None);
        assert_eq!(code, 1, "stderr: {stderr}");
        assert!(stderr.contains(
            "possible commit author or private email [possible-commit-author-or-private-email]"
        ));
        assert!(stderr.contains("private-network address [private-network-address]"));
        assert!(stderr.contains("local absolute user path [local-absolute-user-path]"));
        assert!(stderr.contains("[secret-like-env-reference]"));
        assert!(stderr.contains("agent-ctl privacy --help"));
        assert!(!stderr.contains(&sample));
        assert!(!stderr.contains(&address));
        assert!(!stderr.contains(&local_path));
        assert!(!stderr.contains(&env_line));
    }

    fs::write(repo.path.join("example.txt"), "Reviewed clean content\n").unwrap();
    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("no findings"));
    assert!(!stderr.contains("agent-ctl privacy --help"));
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
        .env_remove("AGENT_CTL_AGENT")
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

fn spawn_ctl(dir: &Path, args: &[&str]) -> Child {
    Command::new(bin_path())
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn agent-ctl")
}

fn wait_ctl(child: Child) -> (i32, String, String) {
    let output = child.wait_with_output().expect("wait agent-ctl");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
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
fn plan_new_uses_largest_archived_sequential_id() {
    let repo = TempRepo::new("new-archive-max");
    write_archive_card(&repo, "T-009", None);
    write_archive_card(&repo, "T-120", None);

    let (code, stdout, stderr) = run_ctl(&repo.path, &["plan", "new", "Next task"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("docs/tasks/T-121.md"));
    assert!(repo
        .path
        .join("docs")
        .join("tasks")
        .join("T-121.md")
        .is_file());
}

#[test]
fn plan_new_rejects_an_explicit_archived_id() {
    let repo = TempRepo::new("new-archive-explicit");
    write_archive_card(&repo, "T-042", None);

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["plan", "new", "Next task", "--id", "T-042"],
        None,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("T-042"));
    assert!(stderr.contains("docs/archive/tasks"));
    assert!(!repo
        .path
        .join("docs")
        .join("tasks")
        .join("T-042.md")
        .exists());
}

#[test]
fn plan_new_allows_a_missing_archive_directory() {
    let repo = TempRepo::new("new-archive-missing");

    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "new", "First task"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(repo
        .path
        .join("docs")
        .join("tasks")
        .join("T-001.md")
        .is_file());
}

#[test]
fn plan_new_reports_archive_access_and_card_data_errors() {
    let inaccessible = TempRepo::new("new-archive-read-error");
    fs::create_dir_all(inaccessible.path.join("docs").join("archive")).unwrap();
    fs::write(
        inaccessible.path.join("docs").join("archive").join("tasks"),
        "not a directory",
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&inaccessible.path, &["plan", "new", "Next task"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("failed to read archive directory"));

    let invalid_parent = TempRepo::new("new-archive-invalid-parent");
    fs::create_dir_all(invalid_parent.path.join("docs")).unwrap();
    fs::write(
        invalid_parent.path.join("docs").join("archive"),
        "not a directory",
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&invalid_parent.path, &["plan", "new", "Next task"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("archive path"));
    assert!(stderr.contains("is not a directory"));

    let malformed = TempRepo::new("new-archive-invalid-card");
    let archive_dir = malformed.path.join("docs").join("archive").join("tasks");
    fs::create_dir_all(&archive_dir).unwrap();
    fs::write(
        archive_dir.join("T-007.md"),
        "---\nid: T-008\ntitle: Archived task\npriority: P1\nstatus: done\nupdated: 2026-11-28\nsummary: Archived task\n---\n",
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&malformed.path, &["plan", "new", "Next task"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("filename stem \"T-007\" must match id \"T-008\""));
}

#[test]
fn plan_new_checks_archive_ids_across_multiple_plans() {
    let repo = TempRepo::new("new-archive-multi-plan");
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(
        repo.path.join(".github").join("harness.toml"),
        "[project]\nuse_sharded_roadmap = true\n\n[plans.alpha]\nindex = \"docs/alpha/roadmap.md\"\ntasks_dir = \"docs/alpha/tasks\"\n\n[plans.beta]\nindex = \"docs/beta/roadmap.md\"\ntasks_dir = \"docs/beta/tasks\"\n",
    )
    .unwrap();
    write_archive_card(&repo, "T-014", Some("alpha"));

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "plan",
            "new",
            "Next task",
            "--plan",
            "beta",
            "--id",
            "T-014",
        ],
        None,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("already exists"));

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["plan", "new", "Next task", "--plan", "beta"],
        None,
    );
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(repo
        .path
        .join("docs")
        .join("beta")
        .join("tasks")
        .join("T-015.md")
        .is_file());
    assert!(!repo
        .path
        .join("docs")
        .join("alpha")
        .join("tasks")
        .join("T-015.md")
        .exists());
}

#[test]
fn concurrent_plan_new_publishes_without_overwriting_cards() {
    let automatic = TempRepo::new("new-concurrent-auto");
    let first = spawn_ctl(&automatic.path, &["plan", "new", "First concurrent task"]);
    let second = spawn_ctl(&automatic.path, &["plan", "new", "Second concurrent task"]);
    let first_result = wait_ctl(first);
    let second_result = wait_ctl(second);
    assert!(first_result.0 == 0 || second_result.0 == 0);
    if first_result.0 == 0 && second_result.0 == 0 {
        let first_card =
            fs::read_to_string(automatic.path.join("docs").join("tasks").join("T-001.md")).unwrap();
        let second_card =
            fs::read_to_string(automatic.path.join("docs").join("tasks").join("T-002.md")).unwrap();
        assert!(first_card.contains("id: T-001"));
        assert!(second_card.contains("id: T-002"));
        assert_ne!(
            first_card.contains("First concurrent task"),
            second_card.contains("First concurrent task")
        );
    } else {
        let loser_result = if first_result.0 == 0 {
            second_result
        } else {
            first_result
        };
        assert_eq!(loser_result.0, 1);
        assert!(loser_result.2.contains("generated task id"));
        assert!(automatic
            .path
            .join("docs")
            .join("tasks")
            .join("T-001.md")
            .is_file());
        assert!(!automatic
            .path
            .join("docs")
            .join("tasks")
            .join("T-002.md")
            .exists());
    }

    let explicit = TempRepo::new("new-concurrent-explicit");
    let first = spawn_ctl(
        &explicit.path,
        &["plan", "new", "First explicit task", "--id", "T-SHARED"],
    );
    let second = spawn_ctl(
        &explicit.path,
        &["plan", "new", "Second explicit task", "--id", "T-SHARED"],
    );
    let first_result = wait_ctl(first);
    let second_result = wait_ctl(second);
    assert_ne!(first_result.0, second_result.0);
    let winner_title = if first_result.0 == 0 {
        "First explicit task"
    } else {
        "Second explicit task"
    };
    let loser_result = if first_result.0 == 0 {
        second_result
    } else {
        first_result
    };
    assert_eq!(loser_result.0, 1);
    assert!(loser_result.2.contains("already exists"));
    let card =
        fs::read_to_string(explicit.path.join("docs").join("tasks").join("T-SHARED.md")).unwrap();
    assert!(card.contains(winner_title));
    assert!(!card.contains(if winner_title == "First explicit task" {
        "Second explicit task"
    } else {
        "First explicit task"
    }));
}

#[test]
fn concurrent_claims_from_linked_worktrees_use_git_compare_and_swap() {
    let repo = TempRepo::new("claim-cas");
    fs::create_dir_all(repo.path.join("docs").join("tasks")).unwrap();
    fs::write(
        repo.path.join("docs").join("tasks").join("T-RACE.md"),
        "---\nid: T-RACE\ntitle: Concurrent claim\npriority: P1\nstatus: ready\nupdated: 2026-12-10\nsummary: Verify concurrent claims\n---\n",
    )
    .unwrap();
    fs::write(repo.path.join("seed.txt"), "initial\n").unwrap();
    run_git(&repo.path, &["add", "."]);
    run_git(&repo.path, &["commit", "-m", "seed"]);

    let linked_path = repo.path.with_file_name(format!(
        "{}-linked",
        repo.path.file_name().unwrap().to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&linked_path);
    run_git(
        &repo.path,
        &[
            "worktree",
            "add",
            "--detach",
            linked_path.to_str().unwrap(),
            "HEAD",
        ],
    );

    let first = spawn_ctl(&repo.path, &["plan", "claim", "T-RACE"]);
    let second = spawn_ctl(&linked_path, &["plan", "claim", "T-RACE"]);
    let results = [wait_ctl(first), wait_ctl(second)];
    let winners: Vec<_> = results.iter().filter(|(code, _, _)| *code == 0).collect();
    assert_eq!(winners.len(), 1, "claim results: {results:?}");
    let loser = results.iter().find(|(code, _, _)| *code != 0).unwrap();
    assert!(matches!(loser.0, 1 | 2), "claim results: {results:?}");
    assert!(
        !loser.2.is_empty(),
        "losing process must report its conflict"
    );

    let (root_code, root_status, root_error) = run_ctl(&repo.path, &["plan", "status"], None);
    assert_eq!(root_code, 0, "stderr: {root_error}");
    let (linked_code, linked_status, linked_error) =
        run_ctl(&linked_path, &["plan", "status"], None);
    assert_eq!(linked_code, 0, "stderr: {linked_error}");
    assert!(root_status.contains("[CLAIMED:in_progress] T-RACE"));
    assert!(linked_status.contains("[CLAIMED:in_progress] T-RACE"));

    let root_owner_marker = format!("worktree={} |", repo.path.display());
    let (owner_path, non_owner_path) = if root_status.contains(&root_owner_marker) {
        (&repo.path, &linked_path)
    } else {
        (&linked_path, &repo.path)
    };
    let (code, _, stderr) = run_ctl(non_owner_path, &["plan", "release", "T-RACE"], None);
    assert_eq!(code, 2, "stderr: {stderr}");
    let (code, _, stderr) = run_ctl(owner_path, &["plan", "release", "T-RACE"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    run_git(
        &repo.path,
        &[
            "worktree",
            "remove",
            "--force",
            linked_path.to_str().unwrap(),
        ],
    );
}

#[cfg(unix)]
#[test]
fn read_only_git_directory_is_reported_separately_from_claim_conflicts() {
    use std::os::unix::fs::PermissionsExt;

    fn set_directory_modes(dir: &Path, mode: u32) {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                set_directory_modes(&path, mode);
            }
        }
        fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
    }

    let repo = TempRepo::new("claim-read-only");
    let git_dir = repo.path.join(".git");
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "claim", "T-HELD", "--force"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    set_directory_modes(&git_dir, 0o555);
    if fs::write(git_dir.join("probe"), "").is_ok() {
        // Root ignores directory modes, so this environment cannot model the sandbox.
        set_directory_modes(&git_dir, 0o755);
        return;
    }
    let claim = run_ctl(&repo.path, &["plan", "claim", "T-NEW", "--force"], None);
    let release = run_ctl(&repo.path, &["plan", "release", "T-HELD"], None);
    set_directory_modes(&git_dir, 0o755);

    for (code, _, stderr) in [claim, release] {
        assert_eq!(code, 1, "stderr: {stderr}");
        assert!(stderr.contains("is read-only for this process"), "{stderr}");
        assert!(!stderr.contains("changed concurrently"), "{stderr}");
    }
}

#[test]
fn expired_claims_are_visible_and_reclaimable_but_progress_does_not_revive_them() {
    let repo = TempRepo::new("claim-expiry");
    fs::create_dir_all(repo.path.join("docs").join("tasks")).unwrap();
    fs::write(
        repo.path.join("docs").join("tasks").join("T-STALE.md"),
        "---\nid: T-STALE\ntitle: Expired claim\npriority: P1\nstatus: ready\nupdated: 2026-12-10\nsummary: Verify expiry handling\n---\n",
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "claim", "T-STALE"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    let refname = "refs/agent-ctl/claims/v1/542d5354414c45";
    let old_oid = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", refname])
            .current_dir(&repo.path)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    let expired = serde_json::json!({
        "version": 1,
        "taskId": "T-STALE",
        "generation": "expired-generation",
        "revision": "expired-revision",
        "entry": {
            "worktree": repo.path.to_string_lossy(),
            "host": "test-host",
            "liveStatus": "in_progress",
            "claimedAtUtc": "2026-12-01T00:00:00Z",
            "updatedAtUtc": "2026-12-01T00:00:00Z",
            "expiresAtUtc": "2026-12-02T00:00:00Z",
            "note": "",
            "checks": []
        }
    })
    .to_string();
    let new_oid = git_blob_oid(&repo.path, expired.as_bytes());
    run_git_with_input(
        &repo.path,
        &["update-ref", "--stdin"],
        format!("update {refname} {new_oid} {old_oid}\n").as_bytes(),
    );

    let (code, stdout, stderr) = run_ctl(&repo.path, &["plan", "status"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("[EXPIRED] T-STALE"));

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &["plan", "progress", "T-STALE", "--check", "must not revive"],
        None,
    );
    assert_eq!(code, 2, "stderr: {stderr}");
    assert!(stderr.contains("has expired"));
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "plan",
            "progress",
            "T-STALE",
            "--force",
            "--check",
            "force must not revive",
        ],
        None,
    );
    assert_eq!(code, 2, "stderr: {stderr}");
    assert!(stderr.contains("has expired"));

    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "claim", "T-STALE"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    let (code, stdout, stderr) = run_ctl(&repo.path, &["plan", "status"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("[CLAIMED:in_progress] T-STALE"));
    assert!(!stdout.contains("[EXPIRED] T-STALE"));

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "plan",
            "claim",
            "T-HUGE",
            "--force",
            "--ttl-minutes",
            "9223372036854775807",
        ],
        None,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("TTL is too large"));
}

#[test]
fn legacy_and_corrupt_claim_state_fail_closed() {
    let repo = TempRepo::new("claim-corrupt");
    let legacy = repo.path.join(".git").join("agent-claims.json");
    fs::write(&legacy, "{\"version\":1,\"claims\":{}}").unwrap();

    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "claim", "T-OLD", "--force"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("legacy claims state exists"));
    assert_eq!(
        fs::read_to_string(&legacy).unwrap(),
        "{\"version\":1,\"claims\":{}}"
    );
    fs::remove_file(legacy).unwrap();
    let legacy_lock = repo.path.join(".git").join("agent-claims.lock");
    fs::write(&legacy_lock, "old writer lock").unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "status"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("legacy claims state exists"));
    assert_eq!(fs::read_to_string(&legacy_lock).unwrap(), "old writer lock");
    fs::remove_file(legacy_lock).unwrap();

    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "plan",
            "progress",
            "T-MISSING",
            "--check",
            "must not create",
        ],
        None,
    );
    assert_eq!(code, 2);
    assert!(stderr.contains("has no claim"));

    let refname = "refs/agent-ctl/claims/v1/542d434f5252555054";
    let corrupt_oid = git_blob_oid(
        &repo.path,
        br#"{"version":1,"taskId":"T-CORRUPT","futureField":true}"#,
    );
    run_git_with_input(
        &repo.path,
        &["update-ref", "--stdin"],
        format!("create {refname} {corrupt_oid}\n").as_bytes(),
    );
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "status"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("invalid or incompatible JSON"));
}

#[test]
fn unsupported_claim_schemas_and_non_blob_refs_fail_closed() {
    let repo = TempRepo::new("claim-git-errors");
    let schema_ref = "refs/agent-ctl/claims/v1/542d534348454d41";
    let incompatible = serde_json::json!({
        "version": 3,
        "taskId": "T-SCHEMA",
        "generation": "generation",
        "revision": "revision",
        "entry": {
            "worktree": repo.path.to_string_lossy(),
            "futureField": true,
            "host": "test-host",
            "liveStatus": "in_progress",
            "claimedAtUtc": "2026-12-01T00:00:00Z",
            "updatedAtUtc": "2026-12-01T00:00:00Z",
            "expiresAtUtc": "2099-12-02T00:00:00Z",
            "note": "",
            "checks": []
        }
    })
    .to_string();
    let schema_oid = git_blob_oid(&repo.path, incompatible.as_bytes());
    run_git_with_input(
        &repo.path,
        &["update-ref", "--stdin"],
        format!("create {schema_ref} {schema_oid}\n").as_bytes(),
    );
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "status"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("unsupported schema version 3"));
    run_git_with_input(
        &repo.path,
        &["update-ref", "--stdin"],
        format!("delete {schema_ref} {schema_oid}\n").as_bytes(),
    );

    let tree_oid = run_git_with_input(
        &repo.path,
        &["hash-object", "-w", "-t", "tree", "--stdin"],
        b"",
    );
    let invalid_object_ref = repo
        .path
        .join(".git")
        .join("refs")
        .join("agent-ctl")
        .join("claims")
        .join("v1")
        .join("542d54524545");
    fs::create_dir_all(invalid_object_ref.parent().unwrap()).unwrap();
    fs::write(invalid_object_ref, format!("{tree_oid}\n")).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "status"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("git cat-file blob"));
}

#[test]
fn claims_record_the_agent_name_and_read_version_one() {
    let repo = TempRepo::new("claim-agent");
    let refname = "refs/agent-ctl/claims/v1/542d4147454e54";
    let record = || -> serde_json::Value {
        let blob = run_git_with_input(&repo.path, &["cat-file", "blob", refname], b"");
        serde_json::from_str(&blob).unwrap()
    };
    let plan = |args: &[&str], agent_env: &str| {
        let args = [&["plan"], args].concat();
        run_ctl_with_env(&repo.path, &args, None, &[("AGENT_CTL_AGENT", agent_env)])
    };

    // A version 1 claim has no agent name, and an update rewrites it as version 2.
    let mut old = serde_json::json!({
        "version": 1,
        "taskId": "T-AGENT",
        "generation": "generation",
        "revision": "revision",
        "entry": {
            "worktree": "elsewhere",
            "host": "test-host",
            "liveStatus": "in_progress",
            "claimedAtUtc": "2026-12-01T00:00:00Z",
            "updatedAtUtc": "2026-12-01T00:00:00Z",
            "expiresAtUtc": "2099-12-02T00:00:00Z",
            "note": "",
            "checks": []
        }
    });
    let store = |value: &serde_json::Value| {
        let oid = git_blob_oid(&repo.path, value.to_string().as_bytes());
        run_git(&repo.path, &["update-ref", refname, &oid]);
    };
    store(&old);
    let (code, stdout, stderr) = plan(&["status"], "");
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("T-AGENT: agent=unknown |"), "{stdout}");
    let (code, _, stderr) = plan(&["claim", "T-AGENT", "--force"], "from-env");
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(record()["version"], 2);
    assert_eq!(record()["entry"]["agent"], "from-env");

    // The option wins over the environment.
    let (code, stdout, stderr) = plan(
        &["claim", "T-AGENT", "--force", "--agent", " codex "],
        "from-env",
    );
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("for agent codex in"), "{stdout}");
    let (code, _, stderr) = plan(&["progress", "T-AGENT", "--check", "ok"], "");
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        record()["entry"]["agent"],
        "codex",
        "progress keeps the name"
    );
    let (code, stdout, _) = run_ctl(&repo.path, &["hook", "session-start"], None);
    assert_eq!(code, 0);
    assert!(stdout.contains("CLAIMED T-AGENT: agent=codex"), "{stdout}");

    // A takeover or a new claim without a name must not keep the previous one.
    let mut foreign = record();
    foreign["entry"]["worktree"] = "elsewhere".into();
    store(&foreign);
    let (code, _, stderr) = plan(&["progress", "T-AGENT", "--force"], "");
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(record()["entry"].get("agent"), None);
    let (code, stdout, _) = plan(&["claim", "T-AGENT", "--force"], "");
    assert_eq!(code, 0);
    assert!(stdout.contains("for agent unknown in"), "{stdout}");

    let long = "x".repeat(65);
    for bad in ["  ", "two\nlines", long.as_str()] {
        let (code, _, stderr) = plan(&["claim", "T-AGENT", "--force", "--agent", bad], "");
        assert_eq!(code, 1, "{bad:?}");
        assert!(stderr.contains("agent"), "{stderr}");
    }

    old["entry"]["agent"] = "codex".into();
    store(&old);
    let (code, _, stderr) = plan(&["status"], "");
    assert_eq!(code, 1);
    assert!(
        stderr.contains("schema version 1 does not allow"),
        "{stderr}"
    );
}

#[test]
fn hook_interactive_approval_outputs_native_and_claude_decisions() {
    let repo = TempRepo::new("interactive-approval");
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(
        repo.path.join(".github").join("harness.toml"),
        "[guardrails]\ninteractive_approval = true\n",
    )
    .unwrap();
    let native = r#"{"toolName":"bash","toolArgs":{"command":"git push origin feature/example"}}"#;
    let (code, stdout, stderr) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(native));
    assert_eq!(code, 0, "stderr: {stderr}");
    let output: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(output["permissionDecision"], "ask");

    let claude = r#"{"hook_event_name":"PreToolUse","tool_name":"bash","tool_input":{"command":"git push origin feature/example"}}"#;
    let (code, stdout, stderr) = run_ctl(&repo.path, &["hook", "pre-tool-use"], Some(claude));
    assert_eq!(code, 0, "stderr: {stderr}");
    let output: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(output["hookSpecificOutput"]["permissionDecision"], "ask");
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
fn privacy_exceptions_use_exact_fingerprints_and_survive_line_moves() {
    let repo = TempRepo::new("privacy-exception-fingerprint");
    let sample = sample_git_arguments();
    assert_eq!(
        test_fingerprint(&sample),
        "38da7cc0509365ef2c29abca7a20dae80107d1787c4fed8b3a513179820948d8"
    );
    fs::create_dir_all(repo.path.join("scripts")).unwrap();
    let file = repo.path.join("scripts").join("arguments.ps1");
    write_privacy_exception(
        &repo,
        "scripts/arguments.ps1",
        "possible-commit-author-or-private-email",
        1,
        "38da7cc0509365ef2c29abca7a20dae80107d1787c4fed8b3a513179820948d8",
        "Documented Git argument example.",
    );

    fs::write(&file, format!("{sample}\n")).unwrap();
    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("suppressed 1 finding"));

    fs::write(&file, format!("Moved unchanged line.\n{sample}\n")).unwrap();
    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("suppressed 1 finding"));

    let edited = sample.replace("--help", "--version");
    fs::write(&file, format!("{edited}\n")).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("has no matching window"));
    assert!(stderr.contains(
        "privacy exception scripts/arguments.ps1 (possible-commit-author-or-private-email)"
    ));
    assert!(stderr.contains("possible commit author or private email"));
    assert!(!stderr.contains("--version"));

    fs::write(&file, format!("{sample}\n{sample}\n")).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("matches multiple windows"));
    assert!(stderr.contains(
        "privacy exception scripts/arguments.ps1 (possible-commit-author-or-private-email)"
    ));
    assert!(stderr.contains("arguments.ps1:1: possible commit author or private email"));
    assert!(stderr.contains("arguments.ps1:2: possible commit author or private email"));
}

#[test]
fn privacy_exceptions_can_apply_multiple_rule_scoped_windows() {
    let repo = TempRepo::new("privacy-exception-multiple");
    let sample = sample_git_arguments();
    let address_line = format!("Endpoint {}.", ["10", "20", "30", "40"].join("."));
    let local_line = format!(
        "Path {}",
        ["D:", "\\", "Users", "\\", "FixtureUser\\repo"].concat()
    );
    let env_line = [".", "env", " secret value"].concat();
    let text = format!("{sample}\n{address_line}\n{local_line}\n{env_line}\n");
    fs::create_dir_all(repo.path.join("scripts")).unwrap();
    fs::write(repo.path.join("scripts").join("example.ps1"), text).unwrap();
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(
        repo.path.join(".github").join("harness.toml"),
        format!(
            "[[privacy.exceptions]]\npath = \"scripts/example.ps1\"\nrule = \"possible-commit-author-or-private-email\"\nline_count = 1\nsha256 = \"38da7cc0509365ef2c29abca7a20dae80107d1787c4fed8b3a513179820948d8\"\nreason = \"Git example\"\n\n[[privacy.exceptions]]\npath = \"scripts/example.ps1\"\nrule = \"private-network-address\"\nline_count = 1\nsha256 = {:?}\nreason = \"Address example\"\n",
            test_fingerprint(&address_line)
        ) + &format!(
            "\n[[privacy.exceptions]]\npath = \"scripts/example.ps1\"\nrule = \"local-absolute-user-path\"\nline_count = 1\nsha256 = {:?}\nreason = \"Path example\"\n\n[[privacy.exceptions]]\npath = \"scripts/example.ps1\"\nrule = \"secret-like-env-reference\"\nline_count = 1\nsha256 = {:?}\nreason = \"Environment example\"\n",
            test_fingerprint(&local_line),
            test_fingerprint(&env_line)
        ),
    )
    .unwrap();

    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("suppressed 4 finding"));
}

#[test]
fn privacy_exceptions_normalize_crlf_and_isolate_the_selected_rule() {
    let repo = TempRepo::new("privacy-exception-rules");
    fs::create_dir_all(repo.path.join("src")).unwrap();
    let file = repo.path.join("src").join("fragment.txt");
    let fragment = [
        "first line  ",
        "Endpoint ",
        &["10", "1", "2", "3"].join("."),
        ".",
    ]
    .concat();
    let normalized_fragment = format!(
        "first line  \nEndpoint {}.",
        ["10", "1", "2", "3"].join(".")
    );
    write_privacy_exception(
        &repo,
        "src/fragment.txt",
        "private-network-address",
        2,
        "d5d148402f1949d633c0e27073428e44b3939555174cfaa313245c9a129d4afb",
        "Documented local endpoint example.",
    );
    assert_eq!(
        test_fingerprint(&normalized_fragment),
        "d5d148402f1949d633c0e27073428e44b3939555174cfaa313245c9a129d4afb"
    );
    fs::write(
        &file,
        format!("{}\r\n{}\r\n", &fragment[..12], &fragment[12..]),
    )
    .unwrap();
    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "stderr: {stderr}");
    assert!(stdout.contains("suppressed 1 finding"));

    let address = ["10", "20", "30", "40"].join(".");
    let path = ["D:", "\\", "Users", "\\", "PrivateUser\\repo"].concat();
    let combined_line = format!("Endpoint {address}; config {path}");
    let isolated = TempRepo::new("privacy-exception-isolation");
    let isolated_file = isolated.path.join("src").join("combined.txt");
    fs::create_dir_all(isolated_file.parent().unwrap()).unwrap();
    fs::write(&isolated_file, &combined_line).unwrap();
    write_privacy_exception(
        &isolated,
        "src/combined.txt",
        "private-network-address",
        1,
        &test_fingerprint(&combined_line),
        "Documented local endpoint example.",
    );
    let (code, stdout, stderr) = run_ctl(&isolated.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stdout.contains("suppressed 1 finding"));
    assert!(stderr.contains("local absolute user path"));
    assert!(!stderr.contains("private-network address"));
}

#[test]
fn privacy_exceptions_fail_closed_for_invalid_sections_and_entries() {
    let repo = TempRepo::new("privacy-exception-invalid");
    fs::write(repo.path.join("example.txt"), "Safe example.\n").unwrap();
    let valid = |suffix: &str| {
        format!(
            "[[privacy.exceptions]]\npath = \"example.txt\"\nrule = \"private-network-address\"\nline_count = 1\nsha256 = \"{}\"\nreason = \"fixture\"{suffix}\n",
            "0".repeat(64)
        )
    };
    let malformed = [
        "[privacy]\nunknown = true\n",
        "[[privacy.exceptions]]\npath = \"src/*.txt\"\nrule = \"private-network-address\"\nline_count = 1\nsha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\nreason = \"fixture\"\n",
        "[[privacy.exceptions]]\npath = \"src/../file.txt\"\nrule = \"private-network-address\"\nline_count = 1\nsha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\nreason = \"fixture\"\n",
        "[[privacy.exceptions]]\npath = \"example.txt\"\nrule = \"unknown-rule\"\nline_count = 1\nsha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\nreason = \"fixture\"\n",
        "[[privacy.exceptions]]\npath = \"example.txt\"\nrule = \"private-network-address\"\nline_count = 1\nsha256 = \"000000000000000000000000000000000000000000000000000000000000000G\"\nreason = \"fixture\"\n",
        "[[privacy.exceptions]]\npath = \"example.txt\"\nrule = \"private-network-address\"\nline_count = 101\nsha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\nreason = \"fixture\"\n",
        "[[privacy.exceptions]]\npath = \"example.txt\"\nrule = \"private-network-address\"\nline_count = 1\nsha256 = \"0000000000000000000000000000000000000000000000000000000000000000\"\nreason = \"   \"\n",
        &valid("\nextra = true"),
    ];
    for config in malformed {
        fs::create_dir_all(repo.path.join(".github")).unwrap();
        fs::write(repo.path.join(".github").join("harness.toml"), config).unwrap();
        let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
        assert_eq!(code, 2, "configuration must fail closed: {stderr}");
        assert!(stderr.contains("Privacy scan error"));
        assert!(!stderr.contains("000000000000"));
    }

    let invalid_paths = [
        "/absolute.txt",
        "C:/absolute.txt",
        "./example.txt",
        "src//example.txt",
        "src\\example.txt",
        "src/{one,two}.txt",
    ];
    for path in invalid_paths {
        write_privacy_exception(
            &repo,
            path,
            "private-network-address",
            1,
            &"0".repeat(64),
            "fixture",
        );
        let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
        assert_eq!(code, 2, "path must fail closed: {path}");
        assert!(stderr.contains("Privacy scan error"));
    }
}

#[test]
fn staged_privacy_exceptions_use_index_config_targets_and_keep_bypasses_closed() {
    let repo = TempRepo::new("privacy-exception-index");
    let sample = sample_git_arguments();
    let file = repo.path.join("scripts").join("arguments.ps1");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, format!("{sample}\n")).unwrap();
    run_git(&repo.path, &["add", "scripts/arguments.ps1"]);
    run_git(&repo.path, &["commit", "-m", "Add indexed example"]);

    write_privacy_exception(
        &repo,
        "scripts/arguments.ps1",
        "possible-commit-author-or-private-email",
        1,
        "38da7cc0509365ef2c29abca7a20dae80107d1787c4fed8b3a513179820948d8",
        "Documented Git argument example.",
    );
    run_git(&repo.path, &["add", ".github/harness.toml"]);
    fs::write(&file, "Changed only in the worktree.\n").unwrap();
    fs::write(
        repo.path.join(".github").join("harness.toml"),
        "broken = [\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(
        code, 0,
        "staged scan must use index config and target: {stderr}"
    );
    assert!(stdout.contains("suppressed 1 finding"));
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 2, "worktree scan must use worktree config");
    assert!(stderr.contains("privacy configuration is invalid TOML"));

    let absent = TempRepo::new("privacy-exception-absent-target");
    write_privacy_exception(
        &absent,
        "src/missing.txt",
        "private-network-address",
        1,
        &"0".repeat(64),
        "fixture",
    );
    run_git(&absent.path, &["add", ".github/harness.toml"]);
    let (code, _, stderr) = run_ctl(&absent.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("target is absent from the index"));

    let no_index_config = TempRepo::new("privacy-exception-no-index-config");
    fs::create_dir_all(no_index_config.path.join(".github")).unwrap();
    fs::write(
        no_index_config.path.join(".github").join("harness.toml"),
        "broken = [\n",
    )
    .unwrap();
    fs::write(
        no_index_config.path.join("staged.txt"),
        format!("Endpoint {}.\n", ["10", "20", "30", "40"].join(".")),
    )
    .unwrap();
    run_git(&no_index_config.path, &["add", "staged.txt"]);
    let (code, _, stderr) = run_ctl(
        &no_index_config.path,
        &["privacy", "scan", "--staged"],
        None,
    );
    assert_eq!(code, 1, "worktree-only config must not affect index scan");
    assert!(stderr.contains("private-network address"));
    assert!(!stderr.contains("configuration is invalid"));

    let bypass = TempRepo::new("privacy-exception-bypass");
    let env_name = [".", "env"].concat();
    fs::write(
        bypass.path.join(&env_name),
        format!("Endpoint {}.\n", ["10", "20", "30", "40"].join(".")),
    )
    .unwrap();
    write_privacy_exception(
        &bypass,
        ".env",
        "private-network-address",
        1,
        &test_fingerprint(&format!("Endpoint {}.", ["10", "20", "30", "40"].join("."))),
        "Fixture for environment-file guard.",
    );
    run_git(&bypass.path, &["add", "-f", ".env", ".github/harness.toml"]);
    let (code, _, stderr) = run_ctl(&bypass.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("environment file must not be committed"));
    assert!(!stderr.contains("private-network address"));

    let author_email = test_email("author", "example.invalid");
    let committer_email = test_email("committer", "example.invalid");
    let overrides = [
        ("GIT_AUTHOR_NAME", "Unapproved Author"),
        ("GIT_AUTHOR_EMAIL", author_email.as_str()),
        ("GIT_COMMITTER_NAME", "Unapproved Committer"),
        ("GIT_COMMITTER_EMAIL", committer_email.as_str()),
    ];
    let (code, _, stderr) = run_ctl_with_env(
        &bypass.path,
        &["privacy", "scan", "--staged"],
        None,
        &overrides,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("Git author and committer identities require review"));

    let ignored_target = TempRepo::new("privacy-exception-force-added-target");
    fs::create_dir_all(ignored_target.path.join("src")).unwrap();
    fs::write(ignored_target.path.join(".gitignore"), "src/ignored.txt\n").unwrap();
    let ignored_line = format!("Endpoint {}.", ["10", "20", "30", "40"].join("."));
    fs::write(
        ignored_target.path.join("src").join("ignored.txt"),
        format!("{ignored_line}\n"),
    )
    .unwrap();
    write_privacy_exception(
        &ignored_target,
        "src/ignored.txt",
        "private-network-address",
        1,
        &test_fingerprint(&ignored_line),
        "Fixture for a force-added tracked target.",
    );
    run_git(
        &ignored_target.path,
        &["add", ".gitignore", ".github/harness.toml"],
    );
    run_git(&ignored_target.path, &["add", "-f", "src/ignored.txt"]);
    let (code, stdout, stderr) =
        run_ctl(&ignored_target.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(
        code, 0,
        "tracked force-added target must be scanned: {stderr}"
    );
    assert!(stdout.contains("suppressed 1 finding"));
}

#[test]
fn staged_privacy_exception_entries_must_be_regular_and_unmerged_free() {
    let unchanged_config = TempRepo::new("privacy-exception-unchanged-config");
    fs::create_dir_all(unchanged_config.path.join("src")).unwrap();
    let unchanged_target = unchanged_config.path.join("src").join("target.txt");
    let unchanged_content = format!("Endpoint {}.\n", ["10", "20", "30", "40"].join("."));
    fs::write(&unchanged_target, &unchanged_content).unwrap();
    write_privacy_exception(
        &unchanged_config,
        "src/target.txt",
        "private-network-address",
        1,
        &test_fingerprint(unchanged_content.trim_end()),
        "Fixture for ordinary staged target validation.",
    );
    run_git(
        &unchanged_config.path,
        &["add", "src/target.txt", ".github/harness.toml"],
    );
    run_git(
        &unchanged_config.path,
        &["commit", "-m", "Add indexed privacy target"],
    );
    let unchanged_oid = git_blob_oid(
        &unchanged_config.path,
        &fs::read(&unchanged_target).expect("read unchanged target"),
    );
    run_git(
        &unchanged_config.path,
        &[
            "update-index",
            "--cacheinfo",
            &format!("120000,{unchanged_oid},src/target.txt"),
        ],
    );
    let (code, _, stderr) = run_ctl(
        &unchanged_config.path,
        &["privacy", "scan", "--staged"],
        None,
    );
    assert_eq!(code, 2);
    assert!(stderr.contains("target index entry must be a regular file"));

    let target_symlink = TempRepo::new("privacy-exception-symlink-target");
    fs::create_dir_all(target_symlink.path.join("src")).unwrap();
    let target = target_symlink.path.join("src").join("linked.txt");
    fs::write(&target, "Safe target.\n").unwrap();
    write_privacy_exception(
        &target_symlink,
        "src/linked.txt",
        "private-network-address",
        1,
        &"0".repeat(64),
        "Fixture for index mode validation.",
    );
    run_git(
        &target_symlink.path,
        &["add", "src/linked.txt", ".github/harness.toml"],
    );
    let target_oid = git_blob_oid(
        &target_symlink.path,
        &fs::read(&target).expect("read target"),
    );
    run_git(
        &target_symlink.path,
        &[
            "update-index",
            "--cacheinfo",
            &format!("120000,{target_oid},src/linked.txt"),
        ],
    );
    let (code, _, stderr) = run_ctl(&target_symlink.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("target index entry must be a regular file"));

    let config_symlink = TempRepo::new("privacy-exception-symlink-config");
    fs::create_dir_all(config_symlink.path.join(".github")).unwrap();
    fs::write(
        config_symlink.path.join(".github").join("harness.toml"),
        "[privacy]\n",
    )
    .unwrap();
    run_git(&config_symlink.path, &["add", ".github/harness.toml"]);
    let config_oid = git_blob_oid(&config_symlink.path, b"[privacy]\n");
    run_git(
        &config_symlink.path,
        &[
            "update-index",
            "--cacheinfo",
            &format!("120000,{config_oid},.github/harness.toml"),
        ],
    );
    let (code, _, stderr) = run_ctl(&config_symlink.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("privacy configuration index entry must be a regular file"));

    let conflicted = TempRepo::new("privacy-exception-unmerged-config");
    fs::create_dir_all(conflicted.path.join(".github")).unwrap();
    let base_oid = git_blob_oid(&conflicted.path, b"[privacy]\n");
    let changed_oid = git_blob_oid(&conflicted.path, b"[privacy]\n# changed\n");
    let index_info = format!(
        "100644 {base_oid} 1\t.github/harness.toml\n100644 {changed_oid} 2\t.github/harness.toml\n"
    );
    run_git_with_input(
        &conflicted.path,
        &["update-index", "--index-info"],
        index_info.as_bytes(),
    );
    let (code, _, stderr) = run_ctl(&conflicted.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("unmerged"));

    let descendant = TempRepo::new("privacy-exception-descendant-index-entry");
    fs::create_dir_all(descendant.path.join("src").join("missing.txt")).unwrap();
    fs::write(
        descendant
            .path
            .join("src")
            .join("missing.txt")
            .join("child.txt"),
        "Safe child.\n",
    )
    .unwrap();
    write_privacy_exception(
        &descendant,
        "src/missing.txt",
        "private-network-address",
        1,
        &"0".repeat(64),
        "Fixture for exact index path matching.",
    );
    run_git(
        &descendant.path,
        &["add", "src/missing.txt/child.txt", ".github/harness.toml"],
    );
    let (code, _, stderr) = run_ctl(&descendant.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("target is absent from the index"));
}

#[test]
fn ordinary_staged_privacy_scan_does_not_validate_unscanned_exception_targets() {
    let repo = TempRepo::new("privacy-exception-staged-scope");
    let address_line = format!("Endpoint {}.\n", ["10", "20", "30", "40"].join("."));
    fs::write(repo.path.join("example.txt"), "Safe indexed content.\n").unwrap();
    write_privacy_exception(
        &repo,
        "example.txt",
        "private-network-address",
        1,
        &test_fingerprint(address_line.trim_end()),
        "Fixture for staged scan scoping.",
    );
    run_git(&repo.path, &["add", "example.txt", ".github/harness.toml"]);
    run_git(&repo.path, &["commit", "-m", "Add privacy configuration"]);

    fs::write(repo.path.join("example.txt"), address_line).unwrap();
    fs::write(repo.path.join("staged.txt"), "Only this file is staged.\n").unwrap();
    run_git(&repo.path, &["add", "staged.txt"]);
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(
        code, 0,
        "unscanned target must not be stale-checked: {stderr}"
    );

    let unsupported = TempRepo::new("privacy-exception-unsupported-target");
    let unsupported_path = unsupported.path.join("src").join("target.bin");
    fs::create_dir_all(unsupported_path.parent().unwrap()).unwrap();
    fs::write(&unsupported_path, b"initial indexed contents\n").unwrap();
    write_privacy_exception(
        &unsupported,
        "src/target.bin",
        "private-network-address",
        1,
        &"0".repeat(64),
        "Fixture for configured target scanability.",
    );
    run_git(
        &unsupported.path,
        &["add", "src/target.bin", ".github/harness.toml"],
    );
    run_git(
        &unsupported.path,
        &["commit", "-m", "Add unsupported target"],
    );
    fs::write(&unsupported_path, b"updated indexed contents\n").unwrap();
    run_git(&unsupported.path, &["add", "src/target.bin"]);
    let (code, _, stderr) = run_ctl(&unsupported.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 2);
    assert!(stderr.contains("privacy exception target is not scannable text"));
}

#[test]
fn privacy_annotations_suppress_only_content_inside_regions() {
    let repo = TempRepo::new("privacy-regions");
    let file = repo.path.join("examples.txt");
    let env_line = [".", "env", " sec", "ret example"].concat();
    let array_line = ["$items = @('", "com", "mit", "')"].concat();
    let address = ["10", "20", "30", "40"].join(".");
    let text = format!(
        "{address}\n# privacy-scan: ignore-start -- synthetic examples\n{env_line}\n{array_line}\n{address}\n# privacy-scan: ignore-end\n{address}\n"
    );
    fs::write(&file, text).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("examples.txt:1: private-network address"));
    assert!(stderr.contains("examples.txt:7: private-network address"));
    assert!(!stderr.contains("examples.txt:3:"));
    assert!(!stderr.contains("examples.txt:4:"));
    assert!(!stderr.contains("examples.txt:5:"));

    fs::write(&file, format!("{env_line}\n{array_line}\n")).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("examples.txt:1:"));
    assert!(stderr.contains("examples.txt:2: possible commit author or private email"));

    fs::write(
        &file,
        format!("<!-- privacy-scan: ignore-start -- synthetic example -->\n{env_line}\n<!-- privacy-scan: ignore-end -->\n"),
    )
    .unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "stderr: {stderr}");

    for (start, end) in [
        (
            "privacy-scan: ignore-start -- fixture",
            "privacy-scan: ignore-end",
        ),
        (
            "# privacy-scan: ignore-start -- fixture",
            "# privacy-scan: ignore-end",
        ),
        (
            "// privacy-scan: ignore-start -- fixture",
            "// privacy-scan: ignore-end",
        ),
        (
            "-- privacy-scan: ignore-start -- fixture",
            "-- privacy-scan: ignore-end",
        ),
        (
            "; privacy-scan: ignore-start -- fixture",
            "; privacy-scan: ignore-end",
        ),
        (
            "/* privacy-scan: ignore-start -- fixture */",
            "/* privacy-scan: ignore-end */",
        ),
    ] {
        fs::write(&file, format!("{start}\n{address}\n{end}\n")).unwrap();
        let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
        assert_eq!(code, 0, "marker: {start}, stderr: {stderr}");
    }
}

#[test]
fn privacy_annotations_fail_closed_for_invalid_regions() {
    let repo = TempRepo::new("privacy-invalid-annotations");
    let file = repo.path.join("examples.txt");
    let address = ["10", "20", "30", "40"].join(".");
    let invalid_annotations = [
        "privacy-scan: ignore-start -- \n",
        "privacy-scan: ignore-start -- example\n",
        "privacy-scan: ignore-end\n",
        "privacy-scan: ignore-start -- outer\nprivacy-scan: ignore-start -- inner\nprivacy-scan: ignore-end\n",
        "privacy-scan: ignore-start -- example\nprivacy-scan: ignore-end extra\n",
        "privacy-scan: ignore-start -- outer\nprivacy-scan: ignore-unknown\nprivacy-scan: ignore-end\n",
        "<!-- privacy-scan: ignore-start -- example\n",
        "privacy-scan: ignore-unknown\n",
    ];
    for annotation in invalid_annotations {
        let text = format!(
            "privacy-scan: ignore-start -- valid example\n{address}\nprivacy-scan: ignore-end\n{annotation}"
        );
        fs::write(&file, text).unwrap();
        let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
        assert_eq!(code, 1, "annotation: {annotation:?}");
        assert!(stderr.contains("examples.txt:2: private-network address"));
        assert!(stderr.contains("annotation"), "stderr: {stderr}");
    }

    let text =
        format!("# privacy-scan: ignore-start -- {address}\nsafe\n# privacy-scan: ignore-end\n");
    fs::write(&file, text).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("examples.txt:1: private-network address"));
}

#[test]
fn privacy_annotations_use_scanned_blob_and_cannot_exempt_environment_files() {
    let repo = TempRepo::new("privacy-region-index");
    let file = repo.path.join("example.txt");
    let address = ["10", "20", "30", "40"].join(".");
    let annotated = format!(
        "// privacy-scan: ignore-start -- test fixture\n{address}\n// privacy-scan: ignore-end\n"
    );
    fs::write(&file, &annotated).unwrap();
    run_git(&repo.path, &["add", "example.txt"]);
    fs::write(&file, &address).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 0, "staged annotation must apply: {stderr}");
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("example.txt:1: private-network address"));

    run_git(&repo.path, &["add", "example.txt"]);
    fs::write(&file, &annotated).unwrap();
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("example.txt:1: private-network address"));
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan"], None);
    assert_eq!(code, 0, "worktree annotation must apply: {stderr}");

    let env_name = [".", "env"].concat();
    fs::write(repo.path.join(&env_name), annotated).unwrap();
    run_git(&repo.path, &["add", "-f", &env_name]);
    let (code, _, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(code, 1);
    assert!(stderr.contains("environment file must not be committed"));

    let overridden_identity = [
        ("GIT_AUTHOR_NAME", "Another Author"),
        ("GIT_AUTHOR_EMAIL", "author@example.invalid"),
    ];
    let (code, _, stderr) = run_ctl_with_env(
        &repo.path,
        &["privacy", "scan", "--staged"],
        None,
        &overridden_identity,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("Git author and committer identities require review"));
}

#[test]
fn privacy_scan_trusts_repository_local_identity() {
    let repo = TempRepo::new("privacy-local-identity");
    run_git(&repo.path, &["config", "user.name", "Repository Author"]);
    run_git(&repo.path, &["config", "user.email", "author@example.com"]);
    fs::write(repo.path.join("README.md"), "Safe staged content.\n").unwrap();
    run_git(&repo.path, &["add", "README.md"]);

    let (code, stdout, stderr) = run_ctl(&repo.path, &["privacy", "scan", "--staged"], None);
    assert_eq!(
        code, 0,
        "matching repository-local identity should not require approval: {stderr}"
    );
    assert_eq!(stdout, "Privacy pre-publish scan: no findings.\n");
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

#[test]
fn english_and_ukrainian_references_keep_the_same_structure() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs");
    let english = fs::read_to_string(docs.join("reference.md")).expect("read reference.md");
    let ukrainian = fs::read_to_string(docs.join("reference.uk.md")).expect("read reference.uk.md");
    assert_eq!(
        reference_structure(&english),
        reference_structure(&ukrainian)
    );
}

fn reference_structure(text: &str) -> Vec<&'static str> {
    let mut in_code_block = false;
    let mut structure = Vec::new();
    for line in text.lines() {
        if line.starts_with("```") {
            in_code_block = !in_code_block;
        } else if in_code_block {
            continue;
        } else if line.starts_with("## ") {
            structure.push("h2");
        } else if line.starts_with("### ") {
            structure.push("h3");
        } else if line.starts_with("<a id=") {
            structure.push("anchor");
        }
    }
    structure
}

/// A linked worktree that is removed even when a test fails.
struct LinkedWorktree {
    path: PathBuf,
}

impl LinkedWorktree {
    fn add(repo: &TempRepo, branch: &str) -> Self {
        let path = repo.path.with_file_name(format!(
            "{}-{branch}",
            repo.path.file_name().unwrap().to_string_lossy()
        ));
        let _ = fs::remove_dir_all(&path);
        run_git(
            &repo.path,
            &["worktree", "add", "-b", branch, path.to_str().unwrap()],
        );
        Self { path }
    }
}

impl Drop for LinkedWorktree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_board_card(root: &Path, tasks_dir: &str, id: &str, status: &str, extra: &str) {
    let dir = root.join(tasks_dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join(format!("{id}.md")),
        format!(
            "---\nid: {id}\ntitle: Card {id}\npriority: P1\nstatus: {status}\n{extra}updated: 2026-12-10\nsummary: Board fixture\n---\n"
        ),
    )
    .unwrap();
}

fn commit_all(root: &Path) {
    run_git(root, &["add", "-A"]);
    run_git(root, &["commit", "--allow-empty", "-m", "fixture"]);
}

fn board_snapshot(dir: &Path) -> (serde_json::Value, String) {
    let (code, stdout, stderr) = run_ctl(dir, &["board", "snapshot", "--json"], None);
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    let value = serde_json::from_str(&stdout).expect("board snapshot is JSON");
    (value, stdout)
}

fn board_card<'a>(snapshot: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
    snapshot["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["id"] == id)
        .unwrap_or_else(|| panic!("card {id} is missing: {snapshot:#}"))
}

fn board_codes(snapshot: &serde_json::Value) -> Vec<&str> {
    snapshot["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect()
}

fn assert_no_path(stdout: &str, root: &Path) {
    let native = root.to_string_lossy().to_lowercase();
    let forward = native.replace('\\', "/");
    let escaped = native.replace('\\', "\\\\");
    let stdout = stdout.to_lowercase();
    for form in [native, forward, escaped] {
        assert!(!stdout.contains(&form), "absolute path {form} in {stdout}");
    }
}

#[test]
fn board_snapshot_reads_default_plan_and_rejects_bad_arguments() {
    let repo = TempRepo::new("board-default");
    write_board_card(&repo.path, "docs/tasks", "T-1", "ready", "");
    write_board_card(
        &repo.path,
        "docs/tasks",
        "T-2",
        "ready",
        "depends_on: [T-1, T-OLD, T-GONE]\n",
    );
    write_archive_card(&repo, "T-OLD", None);
    commit_all(&repo.path);

    let (snapshot, _) = board_snapshot(&repo.path);
    assert_eq!(snapshot["version"], 1);
    assert_eq!(snapshot["complete"], true);
    assert_eq!(snapshot["selectedWorktree"], "feat/test");
    let first = board_card(&snapshot, "T-1");
    assert_eq!(first["column"], "next");
    assert_eq!(first["path"], "docs/tasks/T-1.md");
    let bytes = fs::read(repo.path.join("docs/tasks/T-1.md")).unwrap();
    assert_eq!(first["revision"], format!("{:x}", Sha256::digest(&bytes)));
    assert!(first["state"].is_null() && first["claim"].is_null());
    let second = board_card(&snapshot, "T-2");
    assert_eq!(second["column"], "backlog");
    let blockers = second["blockers"].as_array().unwrap();
    assert!(blockers.contains(&serde_json::json!({"id": "T-1", "reason": "open"})));
    assert!(blockers.contains(&serde_json::json!({"id": "T-GONE", "reason": "missing"})));
    assert!(board_codes(&snapshot).contains(&"dependency_missing"));

    for args in [
        &["board", "snapshot"][..],
        &["board", "snapshot", "--json", "--extra"],
        &["board", "unknown"],
    ] {
        let (code, stdout, stderr) = run_ctl(&repo.path, args, None);
        assert_eq!(code, 2, "{args:?}");
        assert!(stdout.is_empty() && !stderr.is_empty());
    }

    let outside = std::env::temp_dir().join(format!(
        "agent-ctl-board-outside-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&outside).unwrap();
    let (code, stdout, stderr) = run_ctl(&outside, &["board", "snapshot", "--json"], None);
    fs::remove_dir_all(&outside).unwrap();
    assert_eq!(code, 1, "stdout={stdout} stderr={stderr}");
    assert!(stdout.is_empty() && !stderr.is_empty());
}

#[test]
fn board_snapshot_handles_named_plans_invalid_cards_and_empty_repositories() {
    let empty = TempRepo::new("board-empty");
    let (snapshot, _) = board_snapshot(&empty.path);
    assert_eq!(snapshot["cards"], serde_json::json!([]));
    assert_eq!(snapshot["complete"], true);

    let repo = TempRepo::new("board-plans");
    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(
        repo.path.join(".github/harness.toml"),
        "[plans.app]\nindex = \"plans/app.md\"\ntasks_dir = \"plans/app\"\n[plans.infra]\nindex = \"plans/infra.md\"\ntasks_dir = \"plans/infra\"\n",
    )
    .unwrap();
    write_board_card(&repo.path, "plans/app", "APP-1", "proposed", "");
    write_board_card(&repo.path, "plans/infra", "INF-1", "done", "");
    write_board_card(&repo.path, "plans/infra", "INF-BAD", "unknown-state", "");
    commit_all(&repo.path);

    let (snapshot, stdout) = board_snapshot(&repo.path);
    assert_eq!(snapshot["complete"], false);
    assert_eq!(snapshot["cards"].as_array().unwrap().len(), 2);
    assert_eq!(board_card(&snapshot, "APP-1")["plan"], "app");
    assert_eq!(board_card(&snapshot, "INF-1")["column"], "done");
    let diagnostic = &snapshot["diagnostics"][0];
    assert_eq!(diagnostic["code"], "card_invalid");
    assert_eq!(diagnostic["task"], "INF-BAD");
    let message = diagnostic["message"].as_str().unwrap().replace('\\', "/");
    assert!(message.starts_with("plans/infra/INF-BAD.md:"), "{message}");
    assert_no_path(&stdout, &repo.path);
}

#[test]
fn board_snapshot_merges_worktrees_and_claims_without_writing() {
    let repo = TempRepo::new("board-trees");
    for (id, status) in [
        ("T-STALE", "ready"),
        ("T-EDIT", "ready"),
        ("T-OWNED", "ready"),
        ("T-ASK", "in_progress"),
        ("T-EXPIRED", "ready"),
        ("T-LATE", "ready"),
        ("T-ARCH", "ready"),
    ] {
        write_board_card(&repo.path, "docs/tasks", id, status, "");
    }
    fs::write(repo.path.join("docs/tasks/T-BROKEN.md"), "broken\n").unwrap();
    commit_all(&repo.path);
    let old = LinkedWorktree::add(&repo, "old");
    let work = LinkedWorktree::add(&repo, "work");
    let gone = LinkedWorktree::add(&repo, "gone");

    // The selected branch moves on; `old` keeps the previous copies.
    fs::remove_file(repo.path.join("docs/tasks/T-BROKEN.md")).unwrap();
    fs::remove_file(repo.path.join("docs/tasks/T-ARCH.md")).unwrap();
    write_archive_card(&repo, "T-ARCH", None);
    write_board_card(&repo.path, "docs/tasks", "T-STALE", "proposed", "");
    write_board_card(&repo.path, "docs/tasks", "T-LATE", "done", "");
    commit_all(&repo.path);

    write_board_card(&work.path, "docs/tasks", "T-EDIT", "in_progress", "");
    write_board_card(&work.path, "docs/tasks", "T-NEW", "ready", "");
    write_board_card(&work.path, "docs/tasks", "T-ASK", "done", "");
    fs::remove_dir_all(&gone.path).unwrap();

    for (dir, id) in [
        (&old.path, "T-OWNED"),
        (&work.path, "T-EXPIRED"),
        (&old.path, "T-LATE"),
        (&old.path, "T-ARCH"),
        (&old.path, "T-NOCARD"),
    ] {
        // --force skips loading the old broken card that `old` still has.
        let (code, stdout, stderr) = run_ctl(dir, &["plan", "claim", id, "--force"], None);
        assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    }
    write_board_card(&work.path, "docs/tasks", "T-OWNED", "done", "");
    let (code, _, stderr) = run_ctl(
        &repo.path,
        &[
            "plan",
            "claim",
            "T-ASK",
            "--agent",
            "codex",
            "--status",
            "blocked",
            "--note",
            "Which color?",
        ],
        None,
    );
    assert_eq!(code, 0, "{stderr}");
    // Rewrite the expiry of some claims so that it is in the past.
    for id in ["T-EXPIRED", "T-LATE", "T-ARCH"] {
        let hex: String = id.bytes().map(|byte| format!("{byte:02x}")).collect();
        let reference = format!("refs/agent-ctl/claims/v1/{hex}");
        let blob = run_git_with_input(&repo.path, &["cat-file", "blob", &reference], b"");
        let mut record: serde_json::Value = serde_json::from_str(&blob).unwrap();
        record["entry"]["expiresAtUtc"] = "2020-01-01T00:00:00Z".into();
        let oid = git_blob_oid(&repo.path, record.to_string().as_bytes());
        run_git(&repo.path, &["update-ref", &reference, &oid]);
    }

    // Same content with a new timestamp would make `git diff` refresh the index.
    for root in [&repo.path, &old.path, &work.path] {
        let card = root.join("docs/tasks/T-EDIT.md");
        let bytes = fs::read(&card).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&card, bytes).unwrap();
    }
    let trees = || [&repo.path, &old.path, &work.path].map(|root| snapshot_tree(root));
    let before = trees();
    let (snapshot, stdout) = board_snapshot(&repo.path);
    assert_eq!(trees(), before, "board snapshot must not write");

    assert_eq!(snapshot["complete"], true, "{snapshot:#}");
    let stale = board_card(&snapshot, "T-STALE");
    assert_eq!(
        (&stale["status"], &stale["worktree"]),
        (&"proposed".into(), &"feat/test".into())
    );
    let edit = board_card(&snapshot, "T-EDIT");
    assert_eq!(edit["worktree"], "work");
    assert_eq!(edit["column"], "in_progress");
    assert_eq!(edit["unclaimed"], true);
    assert_eq!(board_card(&snapshot, "T-NEW")["worktree"], "work");
    let owned = board_card(&snapshot, "T-OWNED");
    assert_eq!(
        (&owned["status"], &owned["worktree"]),
        (&"ready".into(), &"old".into())
    );
    assert_eq!(owned["claim"]["worktree"], "old");
    assert_eq!(owned["claim"]["agent"], serde_json::Value::Null);
    assert_eq!(owned["column"], "in_progress");
    assert_eq!(owned["unclaimed"], false);
    let ask = board_card(&snapshot, "T-ASK");
    assert_eq!(ask["claim"]["agent"], "codex");
    // The claim owner copy wins over the further `done` copy in `work`.
    assert_eq!(ask["worktree"], "feat/test");
    assert_eq!(
        ask["attention"],
        serde_json::json!({"reason": "question", "message": "Which color?"})
    );
    let expired = board_card(&snapshot, "T-EXPIRED");
    assert_eq!(expired["column"], "needs_you");
    assert_eq!(expired["attention"]["reason"], "claim_expired");
    assert_eq!(expired["claim"]["expired"], true);
    // An expired claim in an old worktree must not hide finished work.
    assert_eq!(board_card(&snapshot, "T-LATE")["column"], "done");
    let cards = snapshot["cards"].as_array().unwrap();
    assert!(!cards.iter().any(|card| card["id"] == "T-ARCH"));
    assert!(snapshot["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "claim_without_card" && d["task"] == "T-NOCARD"));
    let codes = board_codes(&snapshot);
    assert!(codes.contains(&"card_differs"));
    assert!(codes.contains(&"worktree_unavailable"));
    assert!(snapshot["worktrees"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!({"label": "gone", "selected": false, "available": false})));
    for root in [&repo.path, &old.path, &work.path, &gone.path] {
        assert_no_path(&stdout, root);
    }

    // Seen from a linked worktree, that worktree is the selected one.
    let (from_work, _) = board_snapshot(&work.path);
    assert_eq!(from_work["selectedWorktree"], "work");
    assert_eq!(board_card(&from_work, "T-NEW")["column"], "next");
}

#[test]
fn board_snapshot_reports_unreadable_claims_and_worktree_problems() {
    let repo = TempRepo::new("board-errors");
    for id in ["T-1", "T-2", "T-3"] {
        write_board_card(&repo.path, "docs/tasks", id, "ready", "");
    }
    commit_all(&repo.path);
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "claim", "T-2"], None);
    assert_eq!(code, 0, "{stderr}");
    let config = LinkedWorktree::add(&repo, "badconfig");
    let orphan = LinkedWorktree::add(&repo, "orphan");
    fs::create_dir_all(config.path.join(".github")).unwrap();
    fs::write(config.path.join(".github/harness.toml"), "not = [toml\n").unwrap();
    // Replace the history of `orphan` with a root commit that shares no base.
    let tree = run_git_with_input(&orphan.path, &["write-tree"], b"");
    let root = run_git_with_input(
        &orphan.path,
        &["commit-tree", tree.trim(), "-m", "unrelated"],
        b"",
    );
    run_git(&orphan.path, &["reset", "--soft", root.trim()]);
    let oid = git_blob_oid(&repo.path, b"not a claim");
    run_git(
        &repo.path,
        &["update-ref", "refs/agent-ctl/claims/v1/542d31", &oid],
    );

    let (snapshot, stdout) = board_snapshot(&repo.path);
    assert_eq!(snapshot["complete"], false);
    let codes = board_codes(&snapshot);
    for code in ["claim_unreadable", "config_invalid", "no_merge_base"] {
        assert!(codes.contains(&code), "{code}: {snapshot:#}");
    }
    let card = board_card(&snapshot, "T-1");
    assert_eq!(card["worktree"], "feat/test");
    assert!(card["claim"].is_null());
    assert_eq!(card["attention"]["reason"], "claim_unreadable");
    // Only the broken claim is lost; its diagnostic names the task and the ref.
    assert_eq!(board_card(&snapshot, "T-2")["column"], "in_progress");
    assert_eq!(board_card(&snapshot, "T-3")["column"], "next");
    let broken = snapshot["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "claim_unreadable")
        .unwrap();
    assert_eq!(broken["task"], "T-1");
    assert!(broken["message"]
        .as_str()
        .unwrap()
        .contains("refs/agent-ctl/claims/v1/542d31"));
    // Commands that change claims still stop on a broken one.
    let (code, _, stderr) = run_ctl(&repo.path, &["plan", "claim", "T-3"], None);
    assert_ne!(code, 0);
    assert!(stderr.contains("T-1"), "{stderr}");
    for root in [&repo.path, &config.path, &orphan.path] {
        assert_no_path(&stdout, root);
    }
}

/// A running `board serve` child; drop kills exactly that process.
struct BoardServer {
    child: Child,
    port: u16,
    key: String,
}

impl Drop for BoardServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct HttpReply {
    status: u16,
    head: String,
    body: String,
}

impl HttpReply {
    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.body))
    }
}

impl BoardServer {
    fn start(dir: &Path) -> Self {
        let child = Command::new(bin_path())
            .args(["board", "serve", "--no-open"])
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn board serve");
        let mut server = Self {
            child,
            port: 0,
            key: String::new(),
        };
        let stdout = server.child.stdout.take().unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut lines = std::io::BufRead::lines(std::io::BufReader::new(stdout));
            let first = lines.next().and_then(Result::ok).unwrap_or_default();
            let second = lines.next().and_then(Result::ok).unwrap_or_default();
            let _ = sender.send((first, second));
        });
        let (first, second) = receiver
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("board serve printed no link");
        assert!(second.contains("Ctrl+C"), "{second}");
        let url = first
            .strip_prefix("Board: http://127.0.0.1:")
            .unwrap_or_else(|| panic!("unexpected line: {first:?}"));
        let (port, key) = url.split_once("/#key=").expect("key in the link");
        server.port = port.parse().unwrap();
        server.key = key.to_string();
        assert_eq!(server.key.len(), 64);
        assert!(server.key.bytes().all(|b| b.is_ascii_hexdigit()));
        server
    }

    fn connect(&self) -> std::net::TcpStream {
        let stream = std::net::TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(30)))
            .unwrap();
        stream
    }

    fn send(&self, bytes: &[u8]) -> HttpReply {
        let mut stream = self.connect();
        stream.write_all(bytes).unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        read_reply(stream)
    }

    /// `headers` replaces the default `Host`; each one ends with CRLF.
    fn request(&self, method: &str, path: &str, headers: &str) -> HttpReply {
        self.send(format!("{method} {path} HTTP/1.1\r\n{headers}\r\n").as_bytes())
    }

    fn host(&self) -> String {
        format!("Host: 127.0.0.1:{}\r\n", self.port)
    }

    fn get(&self, path: &str) -> HttpReply {
        self.request("GET", path, &self.host())
    }

    fn api(&self, path: &str) -> HttpReply {
        let headers = format!("{}X-Board-Key: {}\r\n", self.host(), self.key);
        self.request("GET", path, &headers)
    }

    fn wait_for(&self, ready: impl Fn(&serde_json::Value) -> bool) -> (serde_json::Value, String) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            let reply = self.api("/api/snapshot");
            assert_eq!(reply.status, 200);
            let value = reply.json();
            if ready(&value) {
                return (value, reply.body);
            }
            assert!(std::time::Instant::now() < deadline, "{value:#}");
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

fn read_reply(mut stream: std::net::TcpStream) -> HttpReply {
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut stream, &mut bytes).expect("read reply");
    let text = String::from_utf8(bytes).expect("UTF-8 reply");
    let (head, body) = text.split_once("\r\n\r\n").expect("reply head");
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    for header in [
        "Cache-Control: no-store",
        "X-Content-Type-Options: nosniff",
        "Referrer-Policy: no-referrer",
        "Cross-Origin-Resource-Policy: same-origin",
        "X-Frame-Options: DENY",
        "Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        "Connection: close",
    ] {
        assert!(head.contains(header), "missing {header} in {head}");
    }
    assert!(!head.to_lowercase().contains("access-control-"), "{head}");
    if status != 405 || !body.is_empty() {
        assert!(
            head.contains(&format!("Content-Length: {}\r\n", body.len())),
            "{head}"
        );
    }
    HttpReply {
        status,
        head: head.to_string(),
        body: body.to_string(),
    }
}

/// Runs a `board serve` command that has to fail at once.
fn board_serve_exit(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let mut child = spawn_ctl(dir, args);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while child.try_wait().unwrap().is_none() {
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{args:?} did not exit");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    wait_ctl(child)
}

#[test]
fn board_serve_guards_data_and_serves_static_page() {
    let repo = TempRepo::new("board-serve");
    write_board_card(&repo.path, "docs/tasks", "T-1", "ready", "");
    commit_all(&repo.path);
    let work = LinkedWorktree::add(&repo, "work");
    write_board_card(&work.path, "docs/tasks", "T-NEW", "ready", "");
    let trees = || [&repo.path, &work.path].map(|root| snapshot_tree(root));
    let before = trees();
    let server = BoardServer::start(&repo.path);
    let mut replies = Vec::new();

    let project = repo.path.file_name().unwrap().to_string_lossy();
    for (path, content_type) in [
        ("/", "text/html"),
        ("/board.css", "text/css"),
        ("/board.js", "text/javascript"),
        ("/view.js?v=1", "text/javascript"),
    ] {
        let reply = server.get(path);
        assert_eq!(reply.status, 200, "{path}");
        assert!(reply.head.contains(content_type), "{path}: {}", reply.head);
        for data in [
            "T-1",
            "T-NEW",
            "Card T",
            project.as_ref(),
            server.key.as_str(),
        ] {
            assert!(!reply.body.contains(data), "{path} holds {data}");
        }
        replies.push(reply);
    }

    let host = server.host();
    let keyed = format!("{host}X-Board-Key: {}\r\n", server.key);
    let snapshot = server.api("/api/snapshot?ignored=1");
    assert_eq!(snapshot.status, 200);
    let value = snapshot.json();
    assert_eq!(value["refreshError"], serde_json::Value::Null);
    assert!(value["ageSeconds"].is_u64() && value["refreshing"].is_boolean());
    assert_eq!(board_card(&value["snapshot"], "T-NEW")["worktree"], "work");
    let listed = board_card(&value["snapshot"], "T-1");
    assert!(listed.get("file").is_none());
    // The names the page reads.
    for name in [
        "id",
        "title",
        "summary",
        "priority",
        "status",
        "path",
        "revision",
        "worktree",
        "column",
        "attention",
        "unclaimed",
        "dependsOn",
        "blockers",
        "claim",
    ] {
        assert!(listed.get(name).is_some(), "card has no {name}: {listed}");
    }
    replies.push(snapshot);

    let card = server.api("/api/cards/T-NEW");
    assert_eq!(card.status, 200);
    let value = card.json();
    let text = fs::read_to_string(work.path.join("docs/tasks/T-NEW.md")).unwrap();
    assert_eq!(value["text"], text);
    assert_eq!(value["id"], "T-NEW");
    assert_eq!(value["path"], "docs/tasks/T-NEW.md");
    assert_eq!(value["worktree"], "work");
    assert_eq!(
        value["revision"],
        format!("{:x}", Sha256::digest(text.as_bytes()))
    );
    replies.push(card);

    let origin = format!("Origin: http://127.0.0.1:{}\r\n", server.port);
    let wrong_key = format!("{host}X-Board-Key: {}\r\n", "0".repeat(64));
    let cases: &[(&str, &str, String, u16)] = &[
        ("GET", "/api/snapshot", host.clone(), 401),
        ("GET", "/api/cards/T-1", host.clone(), 401),
        ("GET", "/api/snapshot", wrong_key, 401),
        ("GET", "/api/snapshot", format!("{keyed}{origin}"), 200),
        ("GET", "/", format!("{host}Sec-Fetch-Site: none\r\n"), 200),
        ("GET", "/", String::new(), 403),
        ("GET", "/", "Host: localhost\r\n".to_string(), 403),
        ("GET", "/", format!("{host}{host}"), 403),
        (
            "GET",
            "/api/snapshot",
            format!("{keyed}Origin: http://example.invalid\r\n"),
            403,
        ),
        (
            "GET",
            "/api/snapshot",
            format!("{keyed}Sec-Fetch-Site: cross-site\r\n"),
            403,
        ),
        (
            "GET",
            "/",
            format!("{host}Sec-Fetch-Site: cross-site\r\n"),
            403,
        ),
        ("POST", "/api/snapshot", keyed.clone(), 405),
        ("HEAD", "/", host.clone(), 405),
        ("GET", "/missing", host.clone(), 404),
        ("GET", "/api/missing", keyed.clone(), 404),
        ("GET", "/api/cards/T-404", keyed.clone(), 404),
        ("GET", "/api/cards/..%2f..%2fAGENTS", keyed.clone(), 404),
        ("GET", "/api/cards/../../AGENTS", keyed.clone(), 404),
        ("GET", "/", format!("{host}Content-Length: 1\r\n"), 400),
        (
            "GET",
            "/",
            format!("{host}X-Long: {}\r\n", "a".repeat(9000)),
            431,
        ),
    ];
    for (method, path, headers, status) in cases {
        let reply = server.request(method, path, headers);
        assert_eq!(reply.status, *status, "{method} {path} {headers:.200}");
        if *status == 405 {
            assert!(reply.head.contains("Allow: GET"), "{}", reply.head);
        }
        replies.push(reply);
    }

    // Garbage, an early disconnect and a stalled head do not stop the server.
    assert_eq!(server.send(b"\x00\xff\xfe garbage\r\n\r\n").status, 400);
    assert_eq!(server.send(b"not http").status, 400);
    drop(server.connect());
    server.connect().write_all(b"GET /api/sn").unwrap();
    let mut stalled = server.connect();
    stalled.write_all(b"GET / HT").unwrap();
    assert_eq!(read_reply(stalled).status, 400);
    assert_eq!(server.get("/").status, 200);

    for reply in &replies {
        for root in [&repo.path, &work.path] {
            assert_no_path(&format!("{}{}", reply.head, reply.body), root);
        }
    }
    assert_eq!(trees(), before, "board serve must not write");
}

#[test]
fn board_serve_refreshes_and_keeps_data_after_errors() {
    let repo = TempRepo::new("board-refresh");
    write_board_card(&repo.path, "docs/tasks", "T-1", "ready", "");
    commit_all(&repo.path);
    let work = LinkedWorktree::add(&repo, "work");
    write_board_card(&work.path, "docs/tasks", "T-NEW", "ready", "");
    let server = BoardServer::start(&repo.path);

    let (code, _, stderr) = run_ctl(&work.path, &["plan", "claim", "T-1"], None);
    assert_eq!(code, 0, "{stderr}");
    let (value, _) =
        server.wait_for(|value| !board_card(&value["snapshot"], "T-1")["claim"].is_null());
    let card = board_card(&value["snapshot"], "T-1");
    assert_eq!(card["claim"]["worktree"], "work");
    for name in [
        "liveStatus",
        "claimedAt",
        "updatedAt",
        "expiresAt",
        "expired",
        "note",
        "checks",
    ] {
        assert!(card["claim"].get(name).is_some(), "claim has no {name}");
    }
    assert_eq!(card["column"], "in_progress");

    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(repo.path.join(".github/harness.toml"), "not = [valid\n").unwrap();
    let (value, body) = server.wait_for(|value| !value["refreshError"].is_null());
    let error = value["refreshError"].as_str().unwrap();
    assert!(error.contains("harness.toml"), "{error}");
    board_card(&value["snapshot"], "T-NEW");
    for root in [&repo.path, &work.path] {
        assert_no_path(&body, root);
    }

    fs::remove_file(work.path.join("docs/tasks/T-NEW.md")).unwrap();
    let gone = server.api("/api/cards/T-NEW");
    assert_eq!(gone.status, 404);
    assert!(gone.json()["error"].as_str().unwrap().contains("gone"));
    assert_no_path(&gone.body, &work.path);
}

#[test]
fn board_serve_rejects_bad_arguments_and_setup_errors() {
    let repo = TempRepo::new("board-serve-errors");
    commit_all(&repo.path);
    for args in [
        &["board", "serve", "--unknown"][..],
        &["board", "serve", "--port"],
        &["board", "serve", "--port", "many"],
        &["board", "serve", "--port", "70000"],
        &["board", "serve", "--port", "1", "--port", "2"],
        &["board", "serve", "extra"],
    ] {
        let (code, stdout, stderr) = board_serve_exit(&repo.path, args);
        assert_eq!(code, 2, "{args:?} {stderr}");
        assert!(stdout.is_empty() && !stderr.is_empty());
    }
    let failed = |dir: &Path, args: &[&str]| {
        let (code, stdout, stderr) = board_serve_exit(dir, args);
        assert_eq!(code, 1, "{args:?} {stderr}");
        assert!(stdout.is_empty() && !stderr.is_empty());
    };

    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port().to_string();
    failed(
        &repo.path,
        &["board", "serve", "--no-open", "--port", &port],
    );

    let outside = std::env::temp_dir().join(format!(
        "agent-ctl-serve-outside-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&outside).unwrap();
    failed(&outside, &["board", "serve", "--no-open"]);
    fs::remove_dir_all(&outside).unwrap();

    fs::create_dir_all(repo.path.join(".github")).unwrap();
    fs::write(repo.path.join(".github/harness.toml"), "not = [valid\n").unwrap();
    failed(&repo.path, &["board", "serve", "--no-open"]);
}
