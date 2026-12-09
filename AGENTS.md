# AGENTS.md — agent-harness

Modular Agentic Development Harness (`Copier` template + native Rust `agent-ctl` CLI + global skills).

## 1. Repository Boundaries

| Boundary | Rule |
| --- | --- |
| Protected branches | Do not force-mutate `main` or `master`. |
| Remote Git | Do not run `git push` or `git fetch` unless the user explicitly instructs you. |
| Git stash | Do not use `git stash` to hide user changes or bypass review. Before stashing, record the status, identify the exact changes, and confirm a restoration plan. Stash only agent-owned changes unless the user explicitly authorizes other changes. Before `drop` or `clear`, identify the stash entries and proceed only on explicit user instruction. Before a merge or branch switch, check the target worktree; if it is dirty, preserve its changes and stop or use a separate clean worktree. |
| Copilot co-author | `.githooks/commit-msg` removes the exact Copilot trailer from new commit messages because `[guardrails].include_copilot_coauthor` is `false`. |
| Process control | Terminate processes only by verified owned PID (`Stop-Process -Id <PID>`). |
| Line endings | Keep UTF-8 and `LF` line endings on all tracked text files (`.bat`/`.cmd` stay `CRLF`). |
| Private data | Before commit or publish, run `agent-ctl privacy scan --staged`. |
| Template isolation | Keep non-Python target profiles in `template/` free of `.py`, `pyproject.toml`, `ruff`, and `.venv` artifacts. |

## Communication and Documentation

- Respond in the user's language unless asked otherwise.
- Write for a developer who may not know the project's terminology.
- Start substantial explanations with the purpose and practical result.
- Explain unfamiliar terms and acronyms on first use. Add a short example when it helps.
- Distinguish implemented behavior, verified facts, assumptions, and proposals.
- Preserve exact commands, identifiers, errors, and important limitations.
- Keep simple answers concise. Adapt depth to the reader and request.
- Apply these rules to human-facing documents and session reports. Keep machine-facing instructions concise and precise.

## 2. Simplified Planning Workflow (`lite` Mode — No `PRD / RFC / ADR` Split)

Do not split work in this repository into separate `PRD`, `RFC`, or `ADR` documents.

| Request Size | Required Action |
| --- | --- |
| **Micro (`<= 2` files, clear behavior)** | State a 3-line plan in chat (*Goal -> Files -> Check*), implement directly, and run targeted checks. Create zero `docs/` files. |
| **Feature (`> 2` files or template/CLI behavior)** | Use `skills/task/SKILL.md`: ask at most 2–3 closed clarifying questions, scaffold **one** `1-Card Spec` in `docs/tasks/<ID>.md` (`agent-ctl plan new "<title>" --priority P1 --sync`), confirm, and implement. |
| **Technical choice (crate / schema / hook rule)** | Append **1 concise row** to `docs/decisions.md` instead of creating separate ADR or RFC files. |
| **CLI or flag contract change** | Update `docs/reference.uk.md` and `docs/reference.md` to match the code. |

## 3. Parallel Roadmap Commands (`agent-ctl`)

Active tasks live in `docs/tasks/<ID>.md` and sync into `docs/roadmap.md` (`<= 25 KB`). Live cross-worktree claims live in `$GIT_COMMON_DIR/agent-claims.json` (untracked).

| Action | Command |
| --- | --- |
| Scaffold a new task card | `agent-ctl plan new "<title>" --priority P1 --sync` |
| Check ready tasks & claims | `agent-ctl plan status --ready` |
| Claim a task | `agent-ctl plan claim <ID> --note "<slice>"` |
| Record check progress | `agent-ctl plan progress <ID> --check "<gate passed>"` |
| Release a claim | `agent-ctl plan release <ID>` |
| Validate cards & budget | `agent-ctl plan validate` |
| Regenerate `docs/roadmap.md` | `agent-ctl plan sync` |

## 4. Verification Gates

Run the smallest check covering your change; run the full E2E suite when `copier.yml`, `template/`, `skills/`, or `agent-ctl` behavior changes:

- Roadmap & docs validation: `agent-ctl plan validate`
- `agent-ctl` lints & unit tests: `.\scripts\Build-AgentCtl.ps1 -Clippy -Test`
- Full template & hook E2E (Windows): `.\scripts\Test-HarnessE2E.ps1`
- Full template & hook E2E (POSIX): `sh ./scripts/test-harness-e2e.sh`
- On Windows, run POSIX E2E in WSL, not Git Bash. If a test checks Unix executable bits and the repository is under `/mnt/<drive>`, confirm WSL metadata support or use a clean WSL-native worktree.
