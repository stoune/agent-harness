---
id: T-WF-16
title: Record the agent in claims and enable claims for Codex
priority: P1
status: ready
depends_on: []
updated: 2026-12-28
summary: Keep claims in Git refs, store the agent name and make claims work from Codex.
---

# T-WF-16: Record the agent in claims and enable claims for Codex

[Specification, section 9](../workflow-implementation.uk.md)

## Goal

- Show which agent holds a claim, not only which worktree.
- Let Codex create, update and release Git-ref claims in this repository without a prompt.

## Non-Goals (Out of Scope)

- Do not move claims out of Git refs. Do not make `.git` writable in Codex.
- Do not guess an unknown agent name.

## Approach & Touched Modules

- Add an optional `agent` field and claim schema version 2 in `plan.rs`. Read versions 1 and 2. Write version 2. Keep the same ref names, so an old CLI fails closed instead of ignoring the claim.
- Set the name from `--agent` or an environment variable. Otherwise show "unknown".
- Add the existing template file `rules/agent-ctl.rules` to `.codex/` in this repository. The repository has no `.codex` directory now.
- Allow `agent-ctl board serve` in the same rule file, here and in the template. The Codex sandbox on Linux and WSL does not let a process listen on `127.0.0.1`; with the rule, a real Codex 0.180.0 run opened the board. On Windows (Codex 0.179.0) the sandbox allows the port.
- Update `skills/task/SKILL.md`: an agent finishes at `local_accepted`; only the user sets `done`. Record a question with `plan progress --status blocked --note`.

## Acceptance Checks

- [ ] Verify that version 1 claims stay readable and an old CLI reports a clear error for version 2.
- [ ] In a trusted project, run claim, progress and release from the default Codex sandbox, in the main and a linked worktree.
- [ ] If the rule does not apply, record the cause and verify that the board shows unclaimed work.
- [ ] Run CLI tests, Clippy, skill mirror checks and harness E2E.
