---
id: T-WF-16
title: Record the agent in claims and enable claims for Codex
priority: P1
status: local_accepted
depends_on: []
updated: 2026-12-29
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

- [x] Verify that version 1 claims stay readable and an old CLI reports a clear error for version 2.
- [x] In a trusted project, run claim, progress and release from the default Codex sandbox, in the main and a linked worktree. Passed with Codex 0.180.0 in WSL. A live run on Windows is open: that Codex is not signed in; only the offline rule check passed.
- [x] If the rule does not apply, record the cause and verify that the board shows unclaimed work. Without the rule, the claim fails with the read-only `.git` error. The board tests cover unclaimed work.
- [x] Run CLI tests, Clippy, skill mirror checks and harness E2E.
