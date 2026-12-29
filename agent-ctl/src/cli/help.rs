use super::PRIVACY_HELP_TEXT;

pub(super) const ROOT: &str = "\
agent-ctl — Fast native CLI for parallel agentic roadmaps and IDE/Git guardrails

USAGE:
  agent-ctl <GROUP> <COMMAND> [OPTIONS]

GROUPS:
  plan     Create and coordinate roadmap tasks.
  board    Read all task cards and claims in this clone.
  decision Manage decision journals.
  workflow Validate definitions and execute declared state transitions.
  hook     Run IDE and Git guardrail hooks.
  privacy  Scan for selected private-data patterns.
  lesson   List and record lessons.
  stitch   Extract and validate design assets and create UI comparisons.

Run `agent-ctl GROUP --help` for commands (for example, `agent-ctl privacy --help`).
Run `agent-ctl GROUP COMMAND --help` for details.

OPTIONS:
  -h, --help       Print help
  -V, --version    Print version
";

fn group_help(group: &str) -> Option<&'static str> {
    match group {
        "plan" => Some(
            "\
USAGE: agent-ctl plan <COMMAND> [OPTIONS]

COMMANDS:
  new       Create a task card.
  status    List tasks and claim refs.
  claim     Claim a task in this clone.
  progress  Record live task progress.
  release   Release a task claim.
  validate  Validate task cards and roadmap budget.
  sync      Generate or check roadmap indexes.

Run `agent-ctl plan <COMMAND> --help` for details.

CLAIM LIMITS:
  Claims coordinate cooperating agents; they do not prevent file writes.
  Expiry uses the local clock and is not a strict lease. Refs are shared only
  by worktrees in this clone. --force is not an authorization check.

MIGRATION AND RECOVERY:
  Before removing legacy JSON/lock, stop all old writers and back up the JSON.
  Old binaries ignore refs; never run them alongside this CLI.
  For a corrupt ref, inspect its exact name and OID before recovery. Delete
  only that ref with its expected old OID; do not remove unknown state blindly.
",
        ),
        "board" => Some(
            "\
USAGE: agent-ctl board <COMMAND> [OPTIONS]

COMMANDS:
  snapshot  Print all task cards of this clone as one JSON document.
  serve     Show the board on a local read-only page.

Run `agent-ctl board <COMMAND> --help` for details.
",
        ),
        "decision" => Some(
            "\
USAGE: agent-ctl decision <COMMAND> [OPTIONS]

COMMANDS:
  init      Initialize a new journal and ID sequence.
  add       Record a decision.
  validate  Validate the decision journal.
  migrate   Plan, preview, or apply a legacy journal migration.

Run `agent-ctl decision <COMMAND> --help` for details.
",
        ),
        "workflow" => Some(
            "\
USAGE: agent-ctl workflow <COMMAND> <DEFINITION> [INSTANCE] [TO]

COMMANDS:
  validate  Validate a workflow definition.
  show      Show its states, transitions, and instructional steps.
  start     Create an instance at the definition's initial state.
  status    Show an instance's current state.
  transition Move an instance along a declared transition.

Transitions update only the instance state. Instructional steps and approvals
are not executed or enforced. Instances reject changed definitions.
",
        ),
        "hook" => Some(
            "\
USAGE: agent-ctl hook <COMMAND> [OPTIONS]

COMMANDS:
  session-start  Provide session context to an agent host.
  pre-tool-use   Check a tool call against guardrails.
  commit-msg     Apply commit message policy.
  normalize-lf   Normalize eligible Git files to LF.

Run `agent-ctl hook <COMMAND> --help` for details.
",
        ),
        "privacy" => Some(PRIVACY_HELP_TEXT),
        "lesson" => Some(
            "\
USAGE: agent-ctl lesson <COMMAND> [OPTIONS]

COMMANDS:
  list  Print recorded lessons.
  add   Record a mistake and its regression check.

Run `agent-ctl lesson <COMMAND> --help` for details.
",
        ),
        "stitch" => Some(
            "\
USAGE: agent-ctl stitch <COMMAND> [OPTIONS]

COMMANDS:
  extract       Inventory or extract assets from a Stitch export.
  validate-svg  Validate SVG assets.
  ui-bench      Create an HTML comparison of two images.

Run `agent-ctl stitch <COMMAND> --help` for details.
",
        ),
        _ => None,
    }
}

fn command_help(group: &str, command: &str) -> Option<&'static str> {
    match (group, command) {
        ("plan", "new") => Some("\
USAGE: agent-ctl plan new <TITLE> [--id <ID>] [--priority <P0..P3|independent>] [--status <STATUS>] [--depends-on <ID,ID>] [--plan <NAME>] [--summary <TEXT>] [--sync]

Create a task card. --id selects an ID; otherwise one is generated.
--priority defaults to P1; --status defaults to ready. --depends-on accepts
comma-separated IDs. --plan selects a configured roadmap; it is required when
multiple roadmaps exist. --summary sets the summary. --sync updates the index.
Statuses: proposed, ready, in_progress, blocked, local_accepted, done, deferred.
"),
        ("plan", "status") => Some("\
USAGE: agent-ctl plan status [--plan <NAME>] [--ready]

List task cards and live/expired claim refs. --plan filters by roadmap.
--ready includes proposed, ready, and in-progress tasks with satisfied
dependencies and no active claim.
"),
        ("plan", "claim") => Some("\
USAGE: agent-ctl plan claim <TASK_ID> [--agent <NAME>] [--status <STATUS>] [--ttl-minutes <MIN>] [--note <TEXT>] [--force]

Claim a task using a compare-and-swap Git ref shared by worktrees in this clone.
--status defaults to in_progress; --ttl-minutes defaults to 240 (minimum 1).
--agent names the claiming agent, such as claude-code or codex. Without it,
AGENT_CTL_AGENT is used; otherwise the agent is shown as unknown.
--note records context. --force permits an ad-hoc ID and can override a claim
from another worktree; use it only after checking ownership. Expired claims
can be reclaimed. Existing legacy JSON claims block this command.
"),
        ("plan", "progress") => Some("\
USAGE: agent-ctl plan progress <TASK_ID> [--agent <NAME>] [--status <STATUS>] [--note <TEXT>] [--check <TEXT>...] [--ttl-minutes <MIN>] [--force]

Record live status, a note, and repeatable --check entries on an existing
Git-ref claim. Progress does not create or revive an absent or expired claim.
--agent or AGENT_CTL_AGENT changes the agent name; otherwise it is kept.
--ttl-minutes defaults to 240 (minimum 1). --force can take over ownership
of an active claim after checking its owner; it cannot revive an expired claim.
"),
        ("plan", "release") => Some("\
USAGE: agent-ctl plan release <TASK_ID> [--force]

Delete a task claim with its expected ref value. Expired claims can be removed
by any worktree. --force can release an active claim owned by another worktree;
check ownership before using it.
"),
        ("plan", "validate") => Some("\
USAGE: agent-ctl plan validate

Validate task cards and configured roadmap index size limits without syncing.
"),
        ("plan", "sync") => Some("\
USAGE: agent-ctl plan sync [--check] [--from-index]

Regenerate roadmap tables from task cards. --check reports differences instead
of writing. --from-index uses staged cards and updates the index when needed;
it can also update the worktree roadmap. The pre-commit hook uses this mode.
"),
        ("board", "snapshot") => Some("\
USAGE: agent-ctl board snapshot --json

Print one JSON snapshot of the task cards from every worktree of this local
clone, together with live claims from Git refs. --json is required. The
command does not write anything. Read errors are listed in diagnostics.
"),
        ("board", "serve") => Some("\
USAGE: agent-ctl board serve [--port <N>] [--no-open]

Serve a read-only board of this local clone on 127.0.0.1 and open it in the
browser. Open the page with the printed link: it holds the key of this run.
--port selects the port; the default 0 picks a free one. --no-open does not
start the browser. Press Ctrl+C to stop.
"),
        ("workflow", "validate") => Some("\
USAGE: agent-ctl workflow validate <FILE>

Validate a versioned TOML workflow definition without changing task data.
"),
        ("workflow", "show") => Some("\
USAGE: agent-ctl workflow show <FILE>

Show states, transitions, and informational steps.
"),
        ("workflow", "start") => Some("\
USAGE: agent-ctl workflow start <DEFINITION> <INSTANCE>

Create a new instance at the definition's initial state. The instance is bound
to the exact definition contents and cannot overwrite an existing file.
"),
        ("workflow", "status") => Some("\
USAGE: agent-ctl workflow status <DEFINITION> <INSTANCE>

Show the current state if the instance still matches the workflow definition.
"),
        ("workflow", "transition") => Some("\
USAGE: agent-ctl workflow transition <DEFINITION> <INSTANCE> <TO>

Persist a transition only when the definition declares an edge from the
instance's current state to <TO>. This does not execute steps or approvals.
"),
        ("decision", "init") => Some("\
USAGE: agent-ctl decision init --confirm-no-previous-ids

Initialize an empty journal and sequence only when no decision IDs have ever
been allocated. Never use this to replace a lost sequence.
"),
        ("decision", "validate") => Some("\
USAGE: agent-ctl decision validate

Validate the decision journal and its ID sequence.
"),
        ("decision", "add") => Some("\
USAGE: agent-ctl decision add --title <TEXT> --rationale <TEXT> --rejected <TEXT> --status <STATUS> [--superseded-by <ID>]

Append a decision with the next ID. Statuses: proposed, accepted, rejected,
superseded, unknown. A superseded decision requires an existing replacement.
"),
        ("decision", "migrate") => Some("\
USAGE:
  agent-ctl decision migrate plan <PLAN_FILE>
  agent-ctl decision migrate preview <PLAN_FILE>
  agent-ctl decision migrate apply <PLAN_FILE> --confirm <SHA256>

Create and review a migration plan before applying it. Review the input and
confirm the exact plan hash printed by preview. A changed input requires a new
plan. Migration does not run during Copier update.
"),
        ("hook", "session-start") => Some("\
USAGE: agent-ctl hook session-start [--host <auto|copilot|claude|codex|opencode>]

Provide branch, worktree, claim, and ready-task context to an agent host.
--host selects the output adapter and defaults to auto. Intended for hooks.
"),
        ("hook", "pre-tool-use") => Some("\
USAGE: agent-ctl hook pre-tool-use [--host <auto|copilot|claude|codex|opencode>]

Read a tool-call JSON payload from stdin and emit a host-specific guardrail
decision. --host selects the output adapter and defaults to auto.
Malformed guardrail configuration is denied. Intended for hooks.
"),
        ("hook", "commit-msg") => Some("\
USAGE: agent-ctl hook commit-msg <MESSAGE_FILE>

Apply the configured commit-message policy to the specified file in place.
Intended for the Git commit-msg hook.
"),
        ("hook", "normalize-lf") => Some("\
USAGE: agent-ctl hook normalize-lf (--staged | --worktree)

Normalize eligible text files from CRLF to LF. --staged updates Git index blobs
and may update matching worktree files without unstaged changes; --worktree
updates changed worktree files. Binary files, symlinks, and configured skips
are excluded.
"),
        ("privacy", "scan") => Some(PRIVACY_HELP_TEXT),
        ("lesson", "list") => Some("\
USAGE: agent-ctl lesson list

Print docs/lessons.md, or report that no lessons file exists.
"),
        ("lesson", "add") => Some("\
USAGE: agent-ctl lesson add --symptom <TEXT> --assumption <TEXT> --check <TEXT> --test <TEXT>

Append a lesson to docs/lessons.md. All four nonempty fields are required:
the symptom, wrong assumption, required check, and regression test.
"),
        ("stitch", "extract") => Some("\
USAGE: agent-ctl stitch extract <EXTRACTED_DIR> [--out <OUT_DIR>]

Inventory assets in an already extracted Stitch export without writing.
--out (or -o) writes extracted assets to the destination directory.
"),
        ("stitch", "validate-svg") => Some("\
USAGE: agent-ctl stitch validate-svg <SVG_FILE_OR_DIR>

Validate a single SVG or SVG files under a directory. Require an SVG root with
viewBox, no text elements, and no Stitch placeholder stub.
"),
        ("stitch", "ui-bench") => Some("\
USAGE: agent-ctl stitch ui-bench --reference <IMG> --candidate <IMG> --out <HTML> [--title <TEXT>]

Generate an HTML comparison using docs/ui-bench/onion-skin-template.html.
--out (or -o) selects the output file. --title sets the report title.
"),
        _ => None,
    }
}

fn takes_value(group: &str, command: &str, arg: &str) -> bool {
    match (group, command) {
        ("board", "serve") => arg == "--port",
        ("plan", "new") => matches!(
            arg,
            "--id" | "--priority" | "--status" | "--depends-on" | "--plan" | "--summary"
        ),
        ("plan", "status") => arg == "--plan",
        ("plan", "claim") => {
            matches!(arg, "--agent" | "--status" | "--ttl-minutes" | "--note")
        }
        ("plan", "progress") => {
            matches!(
                arg,
                "--agent" | "--status" | "--ttl-minutes" | "--note" | "--check"
            )
        }
        ("decision", "migrate") => arg == "--confirm",
        ("decision", "add") => matches!(
            arg,
            "--title" | "--rationale" | "--rejected" | "--status" | "--superseded-by"
        ),
        ("hook", "session-start" | "pre-tool-use") => arg == "--host",
        ("privacy", "scan") => arg == "--approve-git-identities",
        ("lesson", "add") => matches!(arg, "--symptom" | "--assumption" | "--check" | "--test"),
        ("stitch", "extract") => matches!(arg, "-o" | "--out"),
        ("stitch", "ui-bench") => {
            matches!(
                arg,
                "--reference" | "--candidate" | "-o" | "--out" | "--title"
            )
        }
        _ => false,
    }
}

pub(super) fn resolve(args: &[String]) -> Option<&'static str> {
    let group = args.first()?.as_str();
    let group_text = group_help(group)?;
    let Some(command) = args.get(1) else {
        return Some(group_text);
    };
    if matches!(command.as_str(), "-h" | "--help") {
        return Some(group_text);
    }
    let command = command.as_str();
    let command_text = command_help(group, command)?;
    let mut index = 2;
    while let Some(arg) = args.get(index) {
        if matches!(arg.as_str(), "-h" | "--help") {
            return Some(command_text);
        }
        index += if takes_value(group, command, arg) {
            2
        } else {
            1
        };
    }
    None
}
