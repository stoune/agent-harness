# AGENTS.md — agent-harness

Modular Agentic Development Harness (`Copier` template + native Rust `agent-ctl` CLI + global skills).

## 1. Repository Boundaries

| Boundary | Rule |
| --- | --- |
| Protected branches | Do not force-mutate `main` or `master`. |
| Remote Git | Do not run `git push` or `git fetch` unless the user explicitly instructs you. |
| Existing commits | Do not rewrite existing commits, except for the feature rebase in Local Feature Integration. |
| Git stash | Do not use `git stash` to hide user changes or bypass review. Before stashing, record the status, identify the exact changes, and confirm a restoration plan. Stash only agent-owned changes unless the user explicitly authorizes other changes. Before `drop` or `clear`, identify the stash entries and proceed only on explicit user instruction. Before a merge or branch switch, check the target worktree; if it is dirty, preserve its changes and stop or use a separate clean worktree. |
| Agent co-authors | `.githooks/commit-msg` removes the Copilot, Claude Code, Codex, Cursor, and Aider co-author trailers from new commit messages because `[guardrails].include_copilot_coauthor` and `include_agent_coauthors` are `false`. |
| Process control | Terminate processes only by verified owned PID (`Stop-Process -Id <PID>`). |
| Line endings | Keep UTF-8 and `LF` line endings on all tracked text files (`.bat`/`.cmd` stay `CRLF`). |
| Worktree scope | When practical, start the session in the target worktree. Verify its branch before the first change. |
| Command paths | Use worktree-relative shell paths, such as `git status --short` or `.\scripts\Build-AgentCtl.ps1`. |
| Tool scope | If a tool starts elsewhere, target the worktree explicitly. Do not assume directory changes persist between calls. |
| Path exceptions | Use absolute paths only when the tool requires them or no safe relative path exists. |
| Permissions | Never change paths to bypass an approval or access restriction. |
| Live operations | Never assume that the user is unavailable or approves a live, production, physical, publish, or destructive action. Ask explicitly. |
| Unknown confirmation | Treat unanswered confirmation as `unknown`, not as approval or completion. |
| Private data | Before commit or publish, run `agent-ctl privacy scan --staged`. Ask before replacing names, paths, emails, author metadata, secrets, or private addresses. |
| Template isolation | Keep non-Python target profiles in `template/` free of `.py`, `pyproject.toml`, `ruff`, and `.venv` artifacts. |

If a privacy scan reports a false positive, run `agent-ctl privacy --help`. Ask the user to review the finding and its reason before adding an exception.

## Local Feature Integration

- When closing a feature for integration, identify its target branch and feature branch.
- Check `git worktree list` for other active work. If roadmap claims are enabled, check `agent-ctl plan status`. Check both worktrees with `git status --porcelain --untracked-files=all`. If either is dirty or used by someone else, stop and preserve its work.
- Use an existing permitted worktree for the target branch. If none is available, stop and request user action. Do not bypass hooks or approvals.
- Check the feature-only commits and local remote-tracking refs. If a feature commit is shared, its sharing status is uncertain, or the feature has merge commits, stop and ask before rewriting its history. Local refs can be stale.
- Rebase only the feature branch onto the target branch. Resolve conflicts without discarding changes. If blocked, stop and report the rebase state.
- Run the task checks and repository verification gates on the rebased feature branch. If a check fails or is unavailable, stop and report it.
- Run `git merge --ff-only <feature-branch>` in the target worktree. If it fails, stop and report it. Do not create a merge commit.
- After a successful merge, verify that the feature branch is an ancestor of the target branch.
- If the feature branch is checked out in a worktree, leave the worktree and branch intact and report the cleanup blocker. Retry cleanup only after the worktree is safely released.
- Otherwise, delete the integrated local feature branch with `git branch -d <feature-branch>`. Do not force-delete branches.
- Do not fetch, push, delete remote branches, or rewrite the target branch as part of this workflow.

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
| **CLI or flag contract change** | Update `docs/reference.md` and `docs/reference.uk.md` to match the code. Agents read only `docs/reference.md` (English, canonical); `docs/reference.uk.md` is a Ukrainian copy for human readers. |

## 3. Parallel Roadmap Commands (`agent-ctl`)

Active tasks live in `docs/tasks/<ID>.md` and sync into `docs/roadmap.md` (`<= 25 KB`). Live claims use compare-and-swap refs under `refs/agent-ctl/claims/` in the shared Git common directory.

| Action | Command |
| --- | --- |
| Scaffold a new task card | `agent-ctl plan new "<title>" --priority P1 --sync` |
| Check ready tasks & claims | `agent-ctl plan status --ready` |
| Show the board to the user | `agent-ctl board serve` in the background (see `skills/board/SKILL.md`) |
| Claim a task | `agent-ctl plan claim <ID> --agent <your client, such as claude-code or codex> --note "<slice>"` |
| Record check progress | `agent-ctl plan progress <ID> --check "<gate passed>"` |
| Release a claim | `agent-ctl plan release <ID>` |
| Validate cards & budget | `agent-ctl plan validate` |
| Regenerate `docs/roadmap.md` | `agent-ctl plan sync` |

- If you add or update a task, edit only `docs/tasks/<ID>.md`.
- Do not hand-edit the generated table in `docs/roadmap.md`. The pre-commit hook syncs it.
- If `docs/roadmap.md` approaches `25 KB`, move completed task details to `docs/archive/`.

## 4. Verification Gates

Run the smallest check covering your change; run the full E2E suite when `copier.yml`, `template/`, `skills/`, or `agent-ctl` behavior changes:

- Roadmap & docs validation: `agent-ctl plan validate`
- `agent-ctl` lints & unit tests: `.\scripts\Build-AgentCtl.ps1 -Clippy -Test`
- Full template & hook E2E (Windows): `.\scripts\Test-HarnessE2E.ps1`
- Full template & hook E2E (POSIX): `sh ./scripts/test-harness-e2e.sh`
- On Windows, run POSIX E2E in WSL, not Git Bash. If a test checks Unix executable bits and the repository is under `/mnt/<drive>`, confirm WSL metadata support or use a clean WSL-native worktree.

When a change transforms data or configuration, run an offline round-trip test when a bidirectional format exists.
For a live or physical operation, record the baseline, change one value, verify the real read-back, and restore the baseline.
Never report optimistic state, an echo, or an unanswered wait as completed confirmation.
When the work reveals a repeatable mistake, record it with `agent-ctl lesson add`.
