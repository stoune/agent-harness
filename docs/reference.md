# `agent-harness` Technical Reference

> **[Українська версія (reference.uk.md)](./reference.uk.md)** | **[Back to README](../README.md)** | **[Decision Log (decisions.md)](./decisions.md)**

Practical reference for the component layout, `copier.yml` template flags, and `agent-ctl` CLI commands. Architectural decisions and trade-offs are recorded in the single-table log [`docs/decisions.md`](./decisions.md).

---

## 1. Component Layout & Three-Tier Separation

```mermaid
flowchart LR
    subgraph DevMachine["Developer Machine (~/.agents & ~/.cargo/bin)"]
        Skills["Global Skills\n(/bootstrap-harness, /task, /stitch-mockup-to-prd)"]
        Bin["Native CLI\nagent-ctl (1-3 ms)"]
        Tpl["Copier Template\n(copier.yml + template/)"]
    end

    subgraph TargetRepo["Bootstrapped Repository"]
        Core["Tier 1: Core Pack\nAGENTS.md, harness.toml,\nguardrails.json, .githooks/"]
        Packs["Tier 2: Capability Packs\nKotlin | Rust | Python | TS | IaC | UI"]
        Plan["Simplified Plan (lite)\ndocs/tasks/<ID>.md + docs/decisions.md"]
        Claims["refs/agent-ctl/claims/v1/<hex-task-id>\nGit common dir"]
    end

    Skills -->|copier copy / update| Tpl
    Tpl --> Core
    Tpl --> Packs
    Tpl --> Plan
    Bin -->|preToolUse / sessionStart / .githooks| Core
    Bin -->|new / claim / sync / validate| Plan
    Bin -->|expected-old CAS| Claims
```

| Tier | Location | Scope |
|---|---|---|
| **Tier 0 — User Profile** | Global IDE / agent user settings | Personal chat language and formatting preferences — **never copied** into repositories. |
| **Tier 1 — `Core Pack`** | Every bootstrapped project | `AGENTS.md`, `.github/harness.toml`, `.github/hooks/guardrails.json`, `.githooks/{commit-msg,pre-commit,pre-push,post-merge}`, planning skills, an optional lite decision journal, sharded roadmap (`docs/roadmap.md` + `docs/tasks/<ID>.md`), and preflight gates (`Invoke-FastGates.ps1` / `fast-gates.sh`). |
| **Tier 2 — `Capability Packs`** | Opt-in per repository stack | Scoped `.github/instructions/*.instructions.md` (`applyTo`), `verify-*` skills, module boundary checks, and stack-native linters. |

---

## 2. Template Flags (`copier.yml`)

| Flag | Values (Default) | Auto-Detection | Generated Artifacts |
|---|---|---|---|
| `workflow_mode` | `lite` \| `standard` \| `learn` (`lite`) | `lite` by default (`standard` only when `docs/rfcs/` or `docs/adr/` already exist) | **`lite`:** no separate `PRD / RFC / ADR` files — features use one task card via `/task`. **`learn`:** generates tutor instructions and learning skills; selected tracks generate course outlines in `docs/learning/README.md`. |
| `include_decision_log` | `bool` (`true`, only in `lite` mode) | Enabled | Creates the lite decision journal and its ID sequence; set to `false` to omit both. |
| `learn_git`, `learn_docker`, `learn_c`, `learn_python`, `learn_rust`, `learn_zig` | `bool` (`false`, only in `learn` mode) | None | Adds the selected beginner course outline with practical work and knowledge checks. These outlines are curricula, not executable autograders. |
| `include_starter_examples` | `bool` (`true`) | Enabled | Generates sample `docs/tasks/T-001.md`, starter rows in `docs/decisions.md`, and `docs/QUICKSTART-AGENT.md`. |
| `stack_kotlin` | `none` \| `jvm` \| `android` (`none`) | `settings.gradle.kts`, `build.gradle.kts`, `AndroidManifest.xml` | `kotlin.instructions.md`, `verify-kotlin`, `detekt` gate, **Konsist** layer test (`config/konsist/ArchitectureKonsistTest.kt`) + **Kotest Property** snippet. |
| `kotlin_base_package` | `str` (`com.example.app`) | When `stack_kotlin != 'none'` | Base package substituted into `ArchitectureKonsistTest.kt`. |
| `stack_rust` | `bool` (`false`) | `Cargo.toml` | `rust.instructions.md`, `deny.toml` (`cargo-deny`), `verify-rust`, `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo deny`, `cargo modules` gates. |
| `stack_python` | `bool` (`false`) | `pyproject.toml` | `python.instructions.md`, `tach.toml` (module boundaries), `verify-python`, `uv run --locked ruff`, `uv run --locked tach`, and the selected type-checker gate. |
| `python_type_checker` | `mypy` \| `ty` \| `both` (`mypy`) | Only when `stack_python == true` | Selects `python -I -m mypy`, `python -I -m ty check`, or both in the locked Python environment. Python gates run when `pyproject.toml` exists. The project owns checker dependencies, configuration, and scope; the template does not generate `pyproject.toml` or a lockfile. |
| `python_src_root` | `str` (`src`) | When `stack_python == true` | Source root configured in `tach.toml`. |
| `stack_iac` | `bool` (`false`) | `*.tf`, `terragrunt.hcl`, `ansible.cfg` | `iac.instructions.md`, `verify-iac`, `preToolUse` blocks for `destroy` and `apply -auto-approve`, plus `terraform fmt`, `tflint`, `yamllint`, `trivy config` gates. |
| `stack_ts` | `bool` (`false`) | `package.json`, `tsconfig.json` | `typescript.instructions.md`, `.dependency-cruiser.cjs` (cycles & layers), `verify-ts`, `biome check`, `tsc --noEmit`, `depcruise` gates. |
| `has_ui` | `bool` (`false`) | Compose, Web UI, Desktop UI | `stitch-mockup-to-prd` skill, zero-dependency HTML comparison bench (`onion-skin-template.html`), and `New-UiAcceptanceBench.ps1` / `new-ui-acceptance-bench.sh`. |
| `agent_targets` | `str` (`github`) | `github`, `claude`, `codex`, `antigravity`, `opencode`, or `all` | Shared `AGENTS.md`; adds `CLAUDE.md`, `.claude/settings.json`, and `.claude/skills/` for `claude`, `.agent/rules/harness.md` for `antigravity`, `.opencode/opencode.json` for OpenCode skills, instructions, and command permissions, `.codex/hooks.json` and `.codex/rules/agent-ctl.rules` for Codex hooks and claim permissions, and `.agents/skills/` for project skills in Codex and OpenCode. |
| `docs_language` | `str` (`en`) | Localized `README.md` / `docs/` | Generates `.github/instructions/documentation.instructions.md` for all languages. Rules are in English; human docs use `docs_language`. |
| `chat_language` | `str` (`inherit`) | Optional | Interactive agent chat language (`inherit`, `en`, `uk`, etc.). |
| `use_sharded_roadmap` | `bool` (`true`, required by `learn`) | Enabled except in `learn` mode, where it is required | Bounded `docs/roadmap.md` (`<= 25 KB`) + sharded `docs/tasks/<ID>.md` + shared Git-ref claims under `refs/agent-ctl/claims/`. |
| `protected_branches` | `str` (`main, master`) | Default branches | Branches guarded by `preToolUse` against forced switches, recreation, and deletion. A plain switch is allowed. |
| `include_copilot_coauthor` | `bool` (`false`) | None | Writes `guardrails.include_copilot_coauthor` to `.github/harness.toml`; when disabled, the `commit-msg` hook removes the exact Copilot co-author trailers (Copilot CLI and coding agent, VS Code) from new commits. |
| `include_agent_coauthors` | `bool` (`false`) | None | Writes `guardrails.include_agent_coauthors` to `.github/harness.toml`; when disabled, the `commit-msg` hook removes the co-author trailers of Claude Code, Codex, Cursor, and Aider from new commits. If the key is missing from an existing `harness.toml`, these trailers stay. |

See [Windows client compatibility](./client-compatibility.md) for verified surfaces, limitations, and acceptance checks.

### Optional Process and Card Workflows

The repository may select a process graph, a card lifecycle, both, or neither. Set each selection independently in `.github/harness.toml`:

```toml
[workflow]
process_definition = "docs/workflows/lite.toml"

[card_workflow]
definition = "docs/workflows/cards-v1.toml"
```

The process graph uses `.github/workflow.lock` with schema version `1`. The card lifecycle uses `.github/card-workflow.lock` with schema version `2`. Each lock has `lock_version = 1`, `schema_version`, `workflow_id`, `revision`, and the SHA-256 hash of the exact definition bytes. A selected graph requires its matching lock. A partial pair is an error; an unselected graph remains optional. Each resolver validates only the fields in its own selection section, so an invalid sibling selection does not block the other graph. TOML syntax errors remain file-wide. Card workflow resolution does not require process workflow configuration. The lock files are generated or updated only by explicit workflow migration; do not hand-edit them.

The current CLI does not yet expose repository workflow resolution or migration commands. This configuration contract is consumed by the workflow library and will be used by later CLI workflow slices.

When `agent_targets` includes `opencode`, the generated `.opencode/opencode.json` adds the existing `.github/skills` directory and `.github/instructions/*.instructions.md` files to OpenCode discovery. OpenCode resolves configured skill paths from its active working directory, so Copier also generates `.agents/skills/`, which OpenCode finds from subdirectories. Skills that you add only to `.github/skills/` are found only when OpenCode starts at the repository root. Configured instruction files load in every session; OpenCode does not apply their `applyTo` metadata for per-file scoping, so instructions for all generated stacks remain in context.

The same file adds OpenCode permission rules for shell commands:

| Effect | Commands |
|---|---|
| `ask` | `git push`, `git fetch`, `git reset --hard`, `gh pr create`, `gh release create`, `copier update` |
| `deny` | `taskkill /IM`, `Stop-Process -Name`, `pkill`, `killall`; with `stack_iac`, also `terraform destroy` and `tofu destroy` |

These rules match command text and are not a sandbox: other command forms can bypass them, and some harmless commands can trigger a prompt. `opencode --auto` approves `ask` rules but not `deny` rules. OpenCode does not read custom rules from `.github/harness.toml` and does not run `agent-ctl` hooks. The rules use the OpenCode 1 `permission` format and were checked with version 1.19.5.

When `agent_targets` includes `codex`, `.codex/hooks.json` registers `SessionStart` and `PreToolUse` hooks for startup context and supported shell commands. Skills in `.agents/skills/` include canonical templates from `.github/skills/`, so each skill has one source. Codex `PreToolUse` hooks do not support `ask` decisions. When a rule needs approval, its hook denies the command and prints guidance; other hosts retain their native approval behavior.

`.codex/rules/agent-ctl.rules` lets Codex run `agent-ctl plan claim`, `release`, and `progress` outside its sandbox without a prompt, because claims are Git refs and the sandbox keeps `.git` read-only. It also allows `agent-ctl board serve`, because the sandbox on Linux and WSL blocks local ports. Commits, pushes, and other commands still follow your Codex approval settings. Codex loads this file only after you trust the project, and its rules format is experimental. If `.git` is read-only, `plan claim`, `progress`, and `release` name that cause instead of a concurrent change.

When `agent_targets` includes `claude`, `.claude/settings.json` registers `SessionStart` and `PreToolUse` hooks, and Copier generates `.claude/skills/` from the same `.github/skills/` templates.

The optional hook host is `auto`, `copilot`, `claude`, `codex`, or `opencode`; the default `auto` preserves existing payload detection. Explicit `codex` uses the documented nested output and canonical shell input. This flag does not add native OpenCode hook support.

Standalone `.codex/hooks.json` needs no sibling config. Keep authentication and model defaults in user settings. Use a matching `agent-ctl` build, then review and trust the generated hooks in Codex before counting them as active. Template tests do not replace this host setup step.

### Direct `copier` CLI Examples

```powershell
# Kotlin Android + Compose UI (zero Python / zero Rust artifacts)
copier copy --trust --defaults `
  -d project_name=my-android-app `
  -d stack_kotlin=android -d kotlin_base_package=com.example.mobile -d has_ui=true `
  <path-or-git-url-to-agent-harness> .

# Rust + Terraform / Terragrunt
copier copy --trust --defaults `
  -d project_name=edge-infra -d stack_rust=true -d stack_iac=true `
  <path-or-git-url-to-agent-harness> .

# Python Service (uv + ruff + tach + default mypy)
copier copy --trust --defaults `
  -d project_name=billing-service -d stack_python=true -d python_src_root=src `
  <path-or-git-url-to-agent-harness> .

# Select ty, or run both checkers (the project must declare the selected tools)
copier copy --trust --defaults `
  -d project_name=billing-service -d stack_python=true -d python_type_checker=ty `
  <path-or-git-url-to-agent-harness> .

# TypeScript / Web + UI Bench
copier copy --trust --defaults `
  -d project_name=web-portal -d stack_ts=true -d has_ui=true `
  <path-or-git-url-to-agent-harness> .

# Pull upstream updates (and optionally enable a new pack)
copier update --trust --defaults -d stack_iac=true
```

---

## 3. `agent-ctl` Command Reference

### Quick Index for Agents

Use this table to find a command group. Command names, flags, and output are English only. Details for each group follow below.

| Group | Purpose | Main commands | Details |
|---|---|---|---|
| `plan` | Task cards, ready tasks, claims | `new`, `status`, `claim`, `progress`, `release`, `validate`, `sync` | [plan](#agent-ctl-plan-examples) |
| `board` | Snapshot and local page of all cards and claims | `snapshot --json`, `serve` | [board](#agent-ctl-board-examples) |
| `decision` | Decision journal | `validate`, `add`, `migrate plan`, `migrate preview`, `migrate apply` | [decision](#decision-journal-decision) |
| `hook`, `privacy`, `lesson` | Guardrails, privacy scan, lessons | `privacy scan --staged`, `lesson add` | [hook, privacy, and lesson](#agent-ctl-hook-privacy-lesson-examples) |
| `stitch` | Stitch mockup and UI utilities | see the group | [stitch](#agent-ctl-stitch-examples) |

### Navigational Help

The root `agent-ctl --help` shows the available command groups: `plan`, `board`, `decision`, `hook`, `privacy`, `lesson`, and `stitch`. Use `-h` or `--help` at the root, after a group, or after a subcommand to display its help.

```text
agent-ctl --help
agent-ctl plan --help
agent-ctl plan status --help
```

Help exits with status `0`, does not depend on a Git repository or configuration, and has no side effects. For command examples, see [plan](#agent-ctl-plan-examples), [hook, privacy, and lesson](#agent-ctl-hook-privacy-lesson-examples), and [stitch](#agent-ctl-stitch-examples) below.

<a id="agent-ctl-plan-examples"></a>
### Tasks & Parallel Roadmap (`plan`)

```text
agent-ctl plan new <TITLE> [--id <ID>] [--priority <P0..P3|independent>] [--status <STATUS>] [--depends-on <ID,ID>] [--plan <NAME>] [--summary <TEXT>] [--sync]
agent-ctl plan status [--plan <NAME>] [--ready]
agent-ctl plan claim <TASK_ID> [--agent <NAME>] [--status <STATUS>] [--ttl-minutes <MIN>] [--note <TEXT>] [--force]
agent-ctl plan progress <TASK_ID> [--agent <NAME>] [--status <STATUS>] [--note <TEXT>] [--check <TEXT>...] [--ttl-minutes <MIN>] [--force]
agent-ctl plan release <TASK_ID> [--force]
agent-ctl plan validate
agent-ctl plan sync [--check] [--from-index]
```

- Tasks live in separate `docs/tasks/<ID>.md` files, reducing conflicts between parallel agents.
- `plan new` also checks cards in `docs/archive/tasks/` and does not reuse their IDs. An unreadable or invalid archived card causes an explicit error.
- Creating a card requires file system support for hard links. Overwrite protection does not guarantee unique IDs when cards are created concurrently in different plans or worktrees.
- `claim` marks a task as occupied, `progress` records activity, and `release` releases it. These commands do not change the card's persistent status or lock files.
- `--agent` records which agent works, such as `claude-code` or `codex`. Without it, `agent-ctl` uses the `AGENT_CTL_AGENT` environment variable. Otherwise the name is `unknown`; it is never guessed. `progress` in the same worktree keeps the recorded name.
- New and updated claims use schema version 2, even without an agent name. An older `agent-ctl` rejects them with an error, and then its claim commands stop for the whole clone. Update every `agent-ctl` that works with the clone.
- A claim expires and coordinates linked worktrees of one clone. After expiry, it can be claimed again; `progress` alone does not revive it.
- If there is a conflict, check `status` and the owner. Do not use `--force` automatically: it bypasses the ownership check rather than protecting files.
- If the CLI reports corrupt or legacy claim storage, do not delete files or refs blindly. See [inspection and recovery](./claims-git-refs.md#inspection-and-recovery).
- `.githooks/pre-commit` runs `plan sync --from-index` and `plan validate` automatically when task cards or the index are staged.
- `.githooks/pre-push` allows `main`, `feature/*`, `bug/*`, and `hotfix/*` branches. It allows a tag only when `AGENT_APPROVED_GIT_TAG_PUSH` exactly matches its full ref (for example, `refs/tags/v0.6.0`); set it only after the user approves that tag push. Deletions and refs such as `refs/agents/*` remain blocked. This client-side check can be bypassed with `git push --no-verify` or by disabling hooks; use server-side rules for enforcement that clients cannot bypass.

#### Claim implementation

Start with the simple [claim explanation](./claims-git-refs.md). It also has separate levels for the data model and implementation diagrams.

### Workflow definitions (`workflow`)

`agent-ctl workflow validate <FILE>` checks a TOML definition.
`agent-ctl workflow show <FILE>` prints its states, transitions and steps.
Use `agent-ctl workflow start <DEFINITION> <INSTANCE>` to create an instance at
the initial state, `status` to read it, and
`transition <DEFINITION> <INSTANCE> <TO>` to move it along a declared edge.

See the [process guide](./workflows/README.md) and repository examples:
[lite](./workflows/lite.toml) and [standard](./workflows/standard.toml). They illustrate the generated
process examples; they are not task-card statuses. From the repository root,
inspect and check both:

```powershell
.\scripts\Build-AgentCtl.ps1 -Mode Native
.\agent-ctl\target\release\agent-ctl.exe workflow validate .\docs\workflows\lite.toml
.\agent-ctl\target\release\agent-ctl.exe workflow show .\docs\workflows\lite.toml
.\agent-ctl\target\release\agent-ctl.exe workflow validate .\docs\workflows\standard.toml
.\agent-ctl\target\release\agent-ctl.exe workflow show .\docs\workflows\standard.toml
```

States have unique lowercase ASCII IDs, labels, and categories `pending`,
`active`, `blocked`, or `done`. IDs use letters, digits, `_`, or `-`.
Each transition must reference existing states and be unique; every state must
be reachable from `initial`. A transition may return to an earlier state.
`steps` are optional descriptive text, not executable checks. Unknown fields,
including approval rules, are rejected rather than silently ignored.
`revision` is a nonempty label, not a verified immutable snapshot.

Instances are separate TOML files. `start` does not overwrite an existing
instance. Each instance records the workflow ID, revision, exact definition
SHA-256, and current state. A definition edit makes the instance stale; this
version requires starting a new instance and does not migrate it. A transition
changes only the current state. The file is atomically replaced for readers,
but power-loss durability is not guaranteed. Use one writer per instance;
concurrent transitions are not coordinated.

The CLI executes declared state changes, but does not execute natural-language
`steps`, prove human approval, run commands, or update task-card status.
Transitions are therefore manually invoked. To try it, use a temporary
instance path:

```powershell
.\agent-ctl\target\release\agent-ctl.exe workflow start .\docs\workflows\lite.toml .\lite-instance.toml
.\agent-ctl\target\release\agent-ctl.exe workflow status .\docs\workflows\lite.toml .\lite-instance.toml
.\agent-ctl\target\release\agent-ctl.exe workflow transition .\docs\workflows\lite.toml .\lite-instance.toml micro
```

Change a transition target to an undefined ID in a copy of a definition to
see a validation error. Try a valid but undeclared transition on an instance
to see it rejected without changing the state.

<a id="agent-ctl-board-examples"></a>
### Board (`board`)

```text
agent-ctl board snapshot --json
```

The command prints one JSON document with all task cards and claims. It writes nothing, including the Git index. `--json` is required. The document has `version: 1`.

- Each card has one column: `done`, `needs_you`, `in_progress`, `next`, or `backlog`.
- `needs_you` has a reason: `accept`, `question`, `blocked`, `claim_expired`, or `claim_unreadable`.
- A claim that cannot be read does not hide the others. The `claim_unreadable` diagnostic names its task and Git ref.
- `claim.agent` is the agent name, or `null` if the agent did not give one.
- `in_progress` with `unclaimed: true` means the card says work is in progress, but no active claim exists.
- `next` is a `ready` card without blockers. A missing dependency is a blocker.
- All cards of the current worktree count. A card from another worktree counts only if it changed there since the merge base with the current branch.
- The worktree that owns an active claim provides the card. Without an active claim, the most advanced status wins. The `card_differs` diagnostic reports different statuses.
- `diagnostics` lists problems. `complete: false` means some data could not be read.
- The snapshot covers one local clone and its worktrees. It does not see other clones or cloud copies.

#### Local page (`board serve`)

```text
agent-ctl board serve [--port <N>] [--no-open]
```

The command shows the board on a page in your browser. It prints a link and opens it.

- `--port <N>` selects the port. The default is `0`: the system picks a free port.
- `--no-open` does not start the browser.
- The page shows what waits for you, what is in progress and what is next. The backlog and finished tasks are collapsed. A card opens its details and its file. The search covers all sections. The page is in Ukrainian or English, following the browser language.
- The page is read-only. It changes no cards, claims or Git data.
- The page is local. It listens only on `127.0.0.1` and works offline.
- Open it with the printed link. The link holds the key of this run. After a restart, use the new link.
- The page checks for new data while it is visible.
- Press Ctrl+C to stop the server.
- The page covers one local clone and its worktrees, like the snapshot.
- A wrong argument exits with status `2`. A directory without a Git repository, a configuration that cannot be read or a busy port exits with status `1`.

### Decision Journal (`decision`)

For a lite project with the journal enabled, validate it and add a decision:

```powershell
agent-ctl decision validate
agent-ctl decision add --title "Validate inputs" --rationale "Fail early" --rejected "Validate later" --status proposed
```

Copier update never creates, changes, or removes the journal or its sequence. When enabling the journal in an existing project that has never allocated decision IDs, initialize it explicitly with `agent-ctl decision init --confirm-no-previous-ids`. Do not use this command to replace a lost sequence: deleted IDs cannot be recovered from remaining files. If a legacy journal exists, use migration instead.

Decisions use increasing IDs and `.github/decision-sequence.toml`. Do not delete or rewind the sequence: deleted IDs cannot be inferred from remaining files. A missing or corrupt sequence is an error. Claims on tasks and the journal lock are separate; the journal lock coordinates only cooperating operations in the same worktree. Independent worktrees or clones can conflict.

Validation checks the active journal, decision or ADR entries under `docs/archive/` whose names contain `decision` or are `adr`, and Markdown files under `docs/adr/` and `docs/ADR/`. Other archive entries are ignored; IDs outside these locations are not checked. Manual edits do not acquire the CLI lock. Review changes and resolve conflicts before merging.

To migrate an existing four-column English or Ukrainian decision table, explicitly create and inspect a local plan:

```powershell
agent-ctl decision migrate plan .decision-migration.toml
agent-ctl decision migrate preview .decision-migration.toml
agent-ctl decision migrate apply .decision-migration.toml --confirm <SHA256_FROM_PREVIEW>
```

Review the editable TOML plan before preview. Old rows default to `unknown`; explicitly reviewed statuses require `reviewed = true`. Confirm the exact hash printed by preview. Changed inputs require a new plan. Apply leaves a recovery copy and records outcomes in the plan; review both before deleting or committing either. If apply reports a partial result, inspect the journal, counter, backup, and pending output before recovery; do not retry blindly or reuse reserved IDs. Copier update does not perform this migration.

<a id="agent-ctl-hook-privacy-lesson-examples"></a>
### Guardrail Hooks, Privacy, and Lessons (`hook`, `privacy`, `lesson`)

```text
agent-ctl hook session-start [--host <HOST>]
agent-ctl hook pre-tool-use [--host <HOST>]
agent-ctl hook normalize-lf (--staged | --worktree)
agent-ctl hook commit-msg <MESSAGE_FILE>
agent-ctl privacy --help
agent-ctl privacy scan [--staged] [--approve-git-identities <AUTHOR_AND_COMMITTER>]
agent-ctl lesson list
agent-ctl lesson add --symptom <TEXT> --assumption <TEXT> --check <TEXT> --test <TEXT>
```

| Command | Behavior |
|---|---|
| `hook session-start` | Injects concise startup context: current branch, `linked_worktree`, active `[CLAIMED]` tasks, and ready task IDs. |
| `hook pre-tool-use` | Parses tool JSON from `stdin` (**fail-closed** if `harness.toml` is malformed). Blocks name-based process kills (`Stop-Process -Name`, `taskkill /IM`, `pkill`, `killall`), mutating `git stash` subcommands, unapproved `git push`/`fetch`, forced switches to `protected_branches` and their recreation or deletion (a plain `git switch main` is allowed), and custom `deny_rules` (including `terraform destroy` and `apply -auto-approve`). The Git remote gate requests approval instead when `interactive_approval = true`; see below. |
| `hook normalize-lf` | Atomically converts `CRLF -> LF` on text files while skipping binaries, symlinks, and `.bat`/`.cmd` scripts. |
| `hook commit-msg` | Removes agent co-author trailers from a new commit message. `guardrails.include_copilot_coauthor = false` removes the two exact Copilot trailers (Copilot CLI and coding agent, VS Code). `guardrails.include_agent_coauthors = false` removes `Co-authored-by` lines, in any letter case, whose email is `noreply` at `anthropic.com` (Claude Code), `noreply` at `openai.com` (Codex), `cursoragent` at `cursor.com` (Cursor), or `aider` at `aider.chat` (Aider); the display name can vary because it can contain the model name. A value of `true` keeps the matching trailers. Other trailers, `Generated with` lines, and existing commit history are untouched. |
| `privacy scan` | Locally and heuristically checks tracked and non-ignored working-tree files, or staged Git blobs with `--staged`, for specific leak risks: prohibited `.env` files, suspicious environment-variable references, local user paths, private IPv4 addresses, selected author-like text patterns, and—when staged—Git identities. Scan failures are reported explicitly. |
| `lesson list` / `add` | Appends structured root-cause and regression-check entries to `docs/lessons.md`. |

This is a narrow local guard, not a general-purpose secrets or personal-data scanner. It does not detect arbitrary API keys, provider tokens, private keys, or broad PII categories such as names and phone numbers; its rules are heuristics for selected text formats, not comprehensive sensitive-data classification. The scan does not send content externally or validate whether credentials are active. For broader credential or PII detection, use a separate specialized tool, such as [Gitleaks](https://github.com/gitleaks/gitleaks) for secrets or [Microsoft Presidio](https://github.com/data-privacy-stack/presidio) for PII. These tools complement rather than replace `agent-ctl` checks for local paths and Git identities.

Content findings include the matching rule ID. After a scan reports findings, it suggests `agent-ctl privacy --help`. For a false positive, run that help command and ask the user to review the finding and its reason before adding an exception.

#### Privacy Scan Suppression Markers

Use paired standalone marker lines to suppress content findings in a narrowly scoped region. A start marker has the form `privacy-scan: ignore-start -- <reason>`; `<reason>` must contain at least one non-whitespace character. The end marker is `privacy-scan: ignore-end`. A marker must occupy the entire plain or comment line; supported comment wrappers are `#`, `//`, `--`, `;`, `<!-- -->`, and `/* */` (for example, `<!-- privacy-scan: ignore-start -- generated fixture -->`).

Use a comment syntax valid for the file format. Formats without comments, such as JSON, cannot use comment markers without becoming invalid.

<!-- privacy-scan: ignore-start -- Explanation of scanner heuristics, not credentials -->
The marker lines themselves are excluded from the suppressed region and are still scanned. All content findings inside a valid pair are suppressed, including `.env` and secret heuristics. This does not suppress file-level `.env` rejection or Git identity findings. Malformed or unknown marker directives, nested pairs, unmatched end markers, and unclosed start markers produce an explicit finding and disable marker-based suppression in that file; fingerprint exceptions remain independently applicable. Worktree and staged content use their normal scan mode; suppression does not change which content that mode scans.
<!-- privacy-scan: ignore-end -->

Suppression makes real sensitive data inside the region invisible to content checks. Keep each region as small as possible, and review both its reason and contents.

**PowerShell example:** a Git argument array contains `@` and the command name, so the heuristic may mistake the line for an author address. These arguments only display help:

```powershell
# privacy-scan: ignore-start -- Git help arguments, not an author email
$gitArguments = @('commit', '--help')
# privacy-scan: ignore-end
& git @gitArguments
```

**Python example:** this test checks that a sample file does not contain the word `token`; it does not store a credential:

```python
from pathlib import Path

def test_example_has_no_token() -> None:
    # privacy-scan: ignore-start -- Test checks a sample file, not a credential
    assert "token" not in Path(".env.example").read_text(encoding="utf-8")
    # privacy-scan: ignore-end
```

Place the markers in the file itself around the false positive, each on a separate line. Everything outside the pair is scanned as before; to check commit contents, stage the changed file and run `agent-ctl privacy scan --staged`.

#### Content exceptions in `.github/harness.toml`

For a reviewed false positive that cannot be locally marked in the file, add a content-hash exception. Each `[[privacy.exceptions]]` entry identifies one repository-relative file, one supported rule, and one exact adjacent line window. This example matches the argument-array line in the PowerShell example above:

```toml
[[privacy.exceptions]]
path = "scripts/help.ps1"
rule = "possible-commit-author-or-private-email"
line_count = 1
sha256 = "38da7cc0509365ef2c29abca7a20dae80107d1787c4fed8b3a513179820948d8"
reason = "Git help arguments, not an author email"
```

<!-- privacy-scan: ignore-start -- Rule and boundary documentation, not credentials -->
The supported rule IDs are `secret-like-env-reference`, `local-absolute-user-path`, `private-network-address`, and `possible-commit-author-or-private-email`. `path` must be the exact repository-relative path; exceptions do not support regular expressions, path patterns, or global ignores. `line_count` must be from 1 through 100. The hash is SHA-256 of the exact UTF-8 bytes of the adjacent lines joined with LF, with no trailing LF. CRLF is normalized to LF; all other whitespace is preserved. The exception applies only when the matching window is unique. A stale hash or a window that matches more than once fails closed with a finding. Other rules still run on the fragment. File-level `.env` and Git identity checks are not suppressed.
<!-- privacy-scan: ignore-end -->

When the staged `.github/harness.toml` changes, exception targets are also checked from the Git index, even if a target file itself is unchanged. This ensures the staged configuration is checked against the content that would be committed.

The scanner computes fragment hashes only for files with configured exceptions. With no exceptions, it performs no fragment hashing.

The hash is not anonymization: short, predictable content can be guessed, and the fragment remains in the file. Never put secrets in an exception or its reason. Humans must review both the fragment and its reason before accepting an exception. To compute the sample hash without adding a final newline, concatenate the bytes and hash them directly:

```python
import hashlib

# privacy-scan: ignore-start -- Git help arguments, not an author email
fragment = b"$gitArguments = " + b"@(" + b"'commit', '--help')"
# privacy-scan: ignore-end
print(hashlib.sha256(fragment).hexdigest())
```

For a matching `approval_rules` entry, `approval_required_env` (default: `AGENT_APPROVED_LIVE_OPERATION`) grants approval only when its value is a case-insensitive substring of the command and is at least 8 characters long. The value `1` does not grant approval. Ask the user first, then set the variable to the approved command phrase.

Set `guardrails.interactive_approval = true` to emit a native `ask` decision instead of denying commands that require an approval rule or the Git remote gate. It defaults to `false`; unrelated hard denials and invalid rules still deny the command. The interactive prompt was verified in Copilot CLI, but not in VS Code. A non-interactive CLI test denied `ask`; [GitHub documents](https://docs.github.com/en/copilot/reference/hooks-reference#pretooluse-decision-control) the same behavior for CLI autopilot and cloud sessions.

`--staged` inspects the index contents, not the working-tree copies. The scan accepts the effective author and committer identities without approval when both match repository-local `user.name` and `user.email`. If an environment override changes either identity, or no matching repository-local identity exists, the scan reports a privacy finding unless this single invocation includes `--approve-git-identities "Author: <exact name and email>; Committer: <exact name and email>"`. The value must exactly match both identities Git will use, including `GIT_AUTHOR_*` and `GIT_COMMITTER_*` overrides. This approval only acknowledges identity and does not suppress file-content findings.

The generated pre-commit hook optionally reads `AGENT_APPROVED_GIT_IDENTITIES` and forwards its value as one argument. Matching repository-local identities do not need approval. For other identities, set the variable to the exact author-and-committer value for one approved commit; if it is unset or empty, the hook blocks on an identity finding. Prefer command-scoped environment assignment (for example, POSIX: `AGENT_APPROVED_GIT_IDENTITIES='Author: ...; Committer: ...' git commit`). If you set or export it persistently, clear it immediately after that commit (`unset AGENT_APPROVED_GIT_IDENTITIES` in POSIX; `Remove-Item Env:\AGENT_APPROVED_GIT_IDENTITIES` in PowerShell).

<a id="agent-ctl-stitch-examples"></a>
### Stitch Mockup & UI Utilities (`stitch`)

```text
agent-ctl stitch extract <EXTRACTED_DIR> [--out <OUT_DIR>]
agent-ctl stitch validate-svg <SVG_FILE_OR_DIR>
agent-ctl stitch ui-bench --reference <IMG> --candidate <IMG> --out <HTML> [--title <TEXT>]
```

- `stitch extract` extracts `screen.png`, `.svg` files, fenced Markdown SVGs, and Base64 icons inside `code.html` from Stitch exports.
- `stitch validate-svg` checks `<svg>` roots, explicit `viewBox` attributes, and absence of font-dependent `<text>` tags.
- `stitch ui-bench` builds a standalone zero-dependency HTML comparison bench (*Onion Skin / Split Curtain / Difference*).

### Codex hooks setup

The `--host` parameter accepts `auto`, `copilot`, `claude`, `codex`, or `opencode`. The default `auto` keeps the existing format detection. `codex` explicitly sets the nested response and the canonical shell input; it does not add native hooks to OpenCode.

A separate `.codex/hooks.json` does not need an adjacent config file. Configure authentication and models at the user level. Use the matching `agent-ctl` build, then review and trust the hooks in Codex. Template tests do not replace checking this step in the client.
