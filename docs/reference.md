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
        Claims["$GIT_COMMON_DIR/\nagent-claims.json (untracked)"]
    end

    Skills -->|copier copy / update| Tpl
    Tpl --> Core
    Tpl --> Packs
    Tpl --> Plan
    Bin -->|preToolUse / sessionStart / .githooks| Core
    Bin -->|new / claim / sync / validate| Plan
    Bin -->|cross-worktree lock| Claims
```

| Tier | Location | Scope |
|---|---|---|
| **Tier 0 — User Profile** | Global IDE / agent user settings | Personal chat language and formatting preferences — **never copied** into repositories. |
| **Tier 1 — `Core Pack`** | Every bootstrapped project | `AGENTS.md`, `.github/harness.toml`, `.github/hooks/guardrails.json`, `.githooks/{commit-msg,pre-commit,pre-push,post-merge}`, `/task` skill, single-table `docs/decisions.md`, sharded roadmap (`docs/roadmap.md` + `docs/tasks/<ID>.md`), and preflight gates (`Invoke-FastGates.ps1` / `fast-gates.sh`). |
| **Tier 2 — `Capability Packs`** | Opt-in per repository stack | Scoped `.github/instructions/*.instructions.md` (`applyTo`), `verify-*` skills, module boundary checks, and stack-native linters. |

---

## 2. Template Flags (`copier.yml`)

| Flag | Values (Default) | Auto-Detection | Generated Artifacts |
|---|---|---|---|
| `workflow_mode` | `lite` \| `standard` \| `learn` (`lite`) | `lite` by default (`standard` only when `docs/rfcs/` or `docs/adr/` already exist) | **`lite`:** no separate `PRD / RFC / ADR` files — features use one task card via `/task`. **`learn`:** generates tutor instructions and learning skills; selected tracks generate course outlines in `docs/learning/README.md`. |
| `learn_git`, `learn_docker`, `learn_c`, `learn_python`, `learn_rust`, `learn_zig` | `bool` (`false`, only in `learn` mode) | None | Adds the selected beginner course outline with practical work and knowledge checks. These outlines are curricula, not executable autograders. |
| `include_starter_examples` | `bool` (`true`) | Enabled | Generates sample `docs/tasks/T-001.md`, starter rows in `docs/decisions.md`, and `docs/QUICKSTART-AGENT.md`. |
| `stack_kotlin` | `none` \| `jvm` \| `android` (`none`) | `settings.gradle.kts`, `build.gradle.kts`, `AndroidManifest.xml` | `kotlin.instructions.md`, `verify-kotlin`, `detekt` gate, **Konsist** layer test (`config/konsist/ArchitectureKonsistTest.kt`) + **Kotest Property** snippet. |
| `kotlin_base_package` | `str` (`com.example.app`) | When `stack_kotlin != 'none'` | Base package substituted into `ArchitectureKonsistTest.kt`. |
| `stack_rust` | `bool` (`false`) | `Cargo.toml` | `rust.instructions.md`, `deny.toml` (`cargo-deny`), `verify-rust`, `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo deny`, `cargo modules` gates. |
| `stack_python` | `bool` (`false`) | `pyproject.toml` | `python.instructions.md`, `tach.toml` (module boundaries), `verify-python`, `uv run --locked ruff`, `tach`, and the selected type-checker gate. |
| `python_type_checker` | `mypy` \| `ty` \| `both` (`mypy`) | Only when `stack_python == true` | Selects `python -I -m mypy`, `python -I -m ty check`, or both in the locked Python environment. Python gates run when `pyproject.toml` exists. The project owns checker dependencies, configuration, and scope; the template does not generate `pyproject.toml` or a lockfile. |
| `python_src_root` | `str` (`src`) | When `stack_python == true` | Source root configured in `tach.toml`. |
| `stack_iac` | `bool` (`false`) | `*.tf`, `terragrunt.hcl`, `ansible.cfg` | `iac.instructions.md`, `verify-iac`, `preToolUse` blocks for `destroy` and `apply -auto-approve`, plus `terraform fmt`, `tflint`, `yamllint`, `trivy config` gates. |
| `stack_ts` | `bool` (`false`) | `package.json`, `tsconfig.json` | `typescript.instructions.md`, `.dependency-cruiser.cjs` (cycles & layers), `verify-ts`, `biome check`, `tsc --noEmit`, `depcruise` gates. |
| `has_ui` | `bool` (`false`) | Compose, Web UI, Desktop UI | `stitch-mockup-to-prd` skill, zero-dependency HTML comparison bench (`onion-skin-template.html`), and `New-UiAcceptanceBench.ps1` / `new-ui-acceptance-bench.sh`. |
| `agent_targets` | `str` (`github`) | `github`, `claude`, `codex`, `antigravity`, `opencode`, or `all` | Shared `AGENTS.md`; adds `CLAUDE.md` + `.claude/settings.json` for `claude`, `.agent/rules/harness.md` for `antigravity`, and `.opencode/opencode.json` to expose project skills and instruction files to `opencode`. |
| `docs_language` | `str` (`en`) | Localized `README.md` / `docs/` | When `!= 'en'` (e.g. `uk`), adds `.github/instructions/documentation.instructions.md` (machine rules in English, human docs in `docs_language`). |
| `chat_language` | `str` (`inherit`) | Optional | Interactive agent chat language (`inherit`, `en`, `uk`, etc.). |
| `use_sharded_roadmap` | `bool` (`true`, required by `learn`) | Enabled except in `learn` mode, where it is required | Bounded `docs/roadmap.md` (`<= 25 KB`) + sharded `docs/tasks/<ID>.md` + untracked claims in `$GIT_COMMON_DIR/agent-claims.json`. |
| `protected_branches` | `str` (`main, master`) | Default branches | Branches guarded by `preToolUse` against direct switches and force mutations. |
| `include_copilot_coauthor` | `bool` (`false`) | None | Writes `guardrails.include_copilot_coauthor` to `.github/harness.toml`; the `commit-msg` hook removes the exact Copilot co-author trailer from new commits when disabled. |

When `agent_targets` includes `opencode`, the generated `.opencode/opencode.json` adds the existing `.github/skills` directory and `.github/instructions/*.instructions.md` files to OpenCode discovery. OpenCode resolves configured skill paths from its active working directory; start it at the repository root. Configured instruction files load in every session; OpenCode does not apply their `applyTo` metadata for per-file scoping, so instructions for all generated stacks remain in context. This does not add OpenCode hook or permission parity.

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

### Tasks & Parallel Roadmap (`plan`)

```text
agent-ctl plan new <TITLE> [--id <ID>] [--priority <P0..P3|independent>] [--status <STATUS>] [--depends-on <ID,ID>] [--plan <NAME>] [--summary <TEXT>] [--sync]
agent-ctl plan status [--plan <NAME>] [--ready]
agent-ctl plan claim <TASK_ID> [--status <STATUS>] [--ttl-minutes <MIN>] [--note <TEXT>] [--force]
agent-ctl plan progress <TASK_ID> [--status <STATUS>] [--note <TEXT>] [--check <TEXT>...] [--ttl-minutes <MIN>] [--force]
agent-ctl plan release <TASK_ID> [--force]
agent-ctl plan validate
agent-ctl plan sync [--check] [--from-index]
```

- Tasks live in isolated `docs/tasks/<ID>.md` files so parallel agents across `git worktree` checkouts avoid merge conflicts.
- Live session claims (`claim` / `progress` / `release`) reside in `$GIT_COMMON_DIR/agent-claims.json` outside Git tracking.
- `.githooks/pre-commit` runs `plan sync --from-index` and `plan validate` automatically when task cards or the index are staged.
- `.githooks/pre-push` allows only `main`, `feature/*`, and `bug/*` refs as both the local source and remote destination. It rejects tags, deletions, and refs such as `refs/agents/*`. This client-side check can be bypassed with `git push --no-verify` or by disabling hooks; use server-side rules for enforcement that clients cannot bypass.

### Guardrail Hooks, Privacy, and Lessons (`hook`, `privacy`, `lesson`)

```text
agent-ctl hook session-start
agent-ctl hook pre-tool-use
agent-ctl hook normalize-lf (--staged | --worktree)
agent-ctl hook commit-msg <MESSAGE_FILE>
agent-ctl privacy scan [--staged] [--approve-git-identities <AUTHOR_AND_COMMITTER>]
agent-ctl lesson list
agent-ctl lesson add --symptom <TEXT> --assumption <TEXT> --check <TEXT> --test <TEXT>
```

| Command | Behavior |
|---|---|
| `hook session-start` | Injects concise startup context: current branch, `linked_worktree`, active `[CLAIMED]` tasks, and ready task IDs. |
| `hook pre-tool-use` | Parses tool JSON from `stdin` (**fail-closed** if `harness.toml` is malformed). Blocks name-based process kills (`Stop-Process -Name`, `taskkill /IM`, `pkill`, `killall`), mutating `git stash` subcommands, unapproved `git push`/`fetch` (unless `AGENT_ALLOW_GIT_REMOTE=1`), direct `protected_branches` mutations, and custom `deny_rules` (including `terraform destroy` and `apply -auto-approve`). |
| `hook normalize-lf` | Atomically converts `CRLF -> LF` on text files while skipping binaries, symlinks, and `.bat`/`.cmd` scripts. |
| `hook commit-msg` | Removes only the exact Copilot co-author trailer from a new commit message when `guardrails.include_copilot_coauthor = false`; leaves it unchanged when `true`. Other trailers and existing commit history are untouched. |
| `privacy scan` | Heuristically checks tracked and non-ignored working-tree files, or staged Git blobs with `--staged`, for selected patterns such as `.env` files/references, local paths, private IPv4 addresses, and staged Git identities. It is not exhaustive credential detection or a substitute for review. Scan failures are reported explicitly. |
| `lesson list` / `add` | Appends structured root-cause and regression-check entries to `docs/lessons.md`. |

For a matching `approval_rules` entry, `approval_required_env` (default: `AGENT_APPROVED_LIVE_OPERATION`) grants approval only when its value is a case-insensitive substring of the command and is at least 8 characters long. The value `1` does not grant approval. Ask the user first, then set the variable to the approved command phrase.

`--staged` inspects the index contents, not the working-tree copies. The scan accepts the effective author and committer identities without approval when both match repository-local `user.name` and `user.email`. If an environment override changes either identity, or no matching repository-local identity exists, the scan reports a privacy finding unless this single invocation includes `--approve-git-identities "Author: <exact name and email>; Committer: <exact name and email>"`. The value must exactly match both identities Git will use, including `GIT_AUTHOR_*` and `GIT_COMMITTER_*` overrides. This approval only acknowledges identity and does not suppress file-content findings.

The generated pre-commit hook optionally reads `AGENT_APPROVED_GIT_IDENTITIES` and forwards its value as one argument. Matching repository-local identities do not need approval. For other identities, set the variable to the exact author-and-committer value for one approved commit; if it is unset or empty, the hook blocks on an identity finding. Prefer command-scoped environment assignment (for example, POSIX: `AGENT_APPROVED_GIT_IDENTITIES='Author: ...; Committer: ...' git commit`). If you set or export it persistently, clear it immediately after that commit (`unset AGENT_APPROVED_GIT_IDENTITIES` in POSIX; `Remove-Item Env:\AGENT_APPROVED_GIT_IDENTITIES` in PowerShell).

### Stitch Mockup & UI Utilities (`stitch`)

```text
agent-ctl stitch extract <EXTRACTED_DIR> [--out <OUT_DIR>]
agent-ctl stitch validate-svg <SVG_FILE_OR_DIR>
agent-ctl stitch ui-bench --reference <IMG> --candidate <IMG> --out <HTML> [--title <TEXT>]
```

- `stitch extract` extracts `screen.png`, `.svg` files, fenced Markdown SVGs, and Base64 icons inside `code.html` from Stitch exports.
- `stitch validate-svg` checks `<svg>` roots, explicit `viewBox` attributes, and absence of font-dependent `<text>` tags.
- `stitch ui-bench` builds a standalone zero-dependency HTML comparison bench (*Onion Skin / Split Curtain / Difference*).
