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
| `agent_targets` | `str` (`github`) | `github`, `claude`, `codex`, `antigravity`, `opencode`, or `all` | Shared `AGENTS.md`; adds `CLAUDE.md` + `.claude/settings.json` for `claude`, `.agent/rules/harness.md` for `antigravity`, `.opencode/opencode.json` for OpenCode skills and instructions, and `.codex/hooks.json` plus `.agents/skills/` for Codex hooks and project skills. |
| `docs_language` | `str` (`en`) | Localized `README.md` / `docs/` | Generates `.github/instructions/documentation.instructions.md` for all languages. Rules are in English; human docs use `docs_language`. |
| `chat_language` | `str` (`inherit`) | Optional | Interactive agent chat language (`inherit`, `en`, `uk`, etc.). |
| `use_sharded_roadmap` | `bool` (`true`, required by `learn`) | Enabled except in `learn` mode, where it is required | Bounded `docs/roadmap.md` (`<= 25 KB`) + sharded `docs/tasks/<ID>.md` + shared Git-ref claims under `refs/agent-ctl/claims/`. |
| `protected_branches` | `str` (`main, master`) | Default branches | Branches guarded by `preToolUse` against direct switches and force mutations. |
| `include_copilot_coauthor` | `bool` (`false`) | None | Writes `guardrails.include_copilot_coauthor` to `.github/harness.toml`; the `commit-msg` hook removes the exact Copilot co-author trailer from new commits when disabled. |

See [Windows client compatibility](./client-compatibility.md) for verified surfaces, limitations, and acceptance checks.

When `agent_targets` includes `opencode`, the generated `.opencode/opencode.json` adds the existing `.github/skills` directory and `.github/instructions/*.instructions.md` files to OpenCode discovery. OpenCode resolves configured skill paths from its active working directory; start it at the repository root. Configured instruction files load in every session; OpenCode does not apply their `applyTo` metadata for per-file scoping, so instructions for all generated stacks remain in context. This does not add OpenCode hook or permission parity.

When `agent_targets` includes `codex`, `.codex/hooks.json` registers `SessionStart` and `PreToolUse` hooks for startup context and supported shell commands. Skills in `.agents/skills/` include canonical templates from `.github/skills/`, so each skill has one source. Codex `PreToolUse` hooks do not support `ask` decisions. When a rule needs approval, its hook denies the command and prints guidance; other hosts retain their native approval behavior.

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

### Navigational Help

The root `agent-ctl --help` shows the available command groups: `plan`, `hook`, `privacy`, `lesson`, and `stitch`. Use `-h` or `--help` at the root, after a group, or after a subcommand to display its help.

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
agent-ctl plan claim <TASK_ID> [--status <STATUS>] [--ttl-minutes <MIN>] [--note <TEXT>] [--force]
agent-ctl plan progress <TASK_ID> [--status <STATUS>] [--note <TEXT>] [--check <TEXT>...] [--ttl-minutes <MIN>] [--force]
agent-ctl plan release <TASK_ID> [--force]
agent-ctl plan validate
agent-ctl plan sync [--check] [--from-index]
```

- Tasks live in isolated `docs/tasks/<ID>.md` files so parallel agents across `git worktree` checkouts avoid merge conflicts.
- `plan new` also checks cards in `docs/archive/tasks/` and does not reuse their IDs. An unreadable or invalid archived card causes an explicit error.
- Creating a card requires file system support for hard links. Overwrite protection does not guarantee unique IDs when cards are created concurrently in different plans or worktrees.
- Claims (`claim` / `progress` / `release`) are blobs referenced by `refs/agent-ctl/claims/v1/<hex-task-id>`. `git update-ref` with the previously read OID atomically rejects a stale concurrent update within one clone.
- `status` reports expired refs separately. Expiry uses the local clock when a command runs; TTL is not a strict lease, and claims do not prevent file writes. Refs are shared across linked worktrees only in this clone; Git does not hide them, and an explicit refspec or mirror can transfer them.
- The owner is a worktree path, not a session or authenticated identity. `--force` bypasses this check; it is not authorization or file-write protection.
- A corrupt ref/blob, unknown schema version, or unknown field produces an explicit error; commands do not treat it as an unclaimed task. `progress` does not create or revive a claim, even with `--force`: run `claim` first. An expired claim can be reclaimed with `claim`; `release` of an expired claim uses the expected OID.
- One corrupt or incompatible claim blocks all claim commands. To recover, stop all writers, preserve the ref/blob OID outside the repository, inspect the exact ref and its OID, then delete only that ref with `git update-ref -d <exact-ref> <expected-old-oid>` (for example, `git update-ref -d refs/agent-ctl/claims/v1/<hex-task-id> <expected-old-oid>`). Check `agent-ctl plan status` afterward. Do not remove a ref automatically when its contents are unknown.
- If legacy JSON appears between the checks after a CAS, the command reports an error even though the ref may already have changed. Do not retry the mutation blindly: stop old writers, inspect both refs and the legacy file, then restore one consistent state.
- Migration from the old `agent-claims.json` is not automatic and does not import temporary claims; re-claim needed tasks after the maintenance window. Stop every old writer in every worktree, copy and verify a backup outside the Git common directory, then retire the old claims. Only after confirming that no process is running, remove the legacy JSON and lock, start the new CLI, and check `agent-ctl plan status` before resuming work. The new CLI refuses to operate while it sees a legacy file or lock. Old binaries ignore refs and can recreate the JSON file, so do not run them alongside the new CLI. A later new-CLI command detects a legacy file but cannot eliminate a race with an old writer started after that check.
- `.githooks/pre-commit` runs `plan sync --from-index` and `plan validate` automatically when task cards or the index are staged.
- `.githooks/pre-push` allows only `main`, `feature/*`, and `bug/*` refs as both the local source and remote destination. It rejects tags, deletions, and refs such as `refs/agents/*`. This client-side check can be bypassed with `git push --no-verify` or by disabling hooks; use server-side rules for enforcement that clients cannot bypass.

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
| `hook pre-tool-use` | Parses tool JSON from `stdin` (**fail-closed** if `harness.toml` is malformed). Blocks name-based process kills (`Stop-Process -Name`, `taskkill /IM`, `pkill`, `killall`), mutating `git stash` subcommands, unapproved `git push`/`fetch`, direct `protected_branches` mutations, and custom `deny_rules` (including `terraform destroy` and `apply -auto-approve`). The Git remote gate requests approval instead when `interactive_approval = true`; see below. |
| `hook normalize-lf` | Atomically converts `CRLF -> LF` on text files while skipping binaries, symlinks, and `.bat`/`.cmd` scripts. |
| `hook commit-msg` | Removes only the exact Copilot co-author trailer from a new commit message when `guardrails.include_copilot_coauthor = false`; leaves it unchanged when `true`. Other trailers and existing commit history are untouched. |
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
