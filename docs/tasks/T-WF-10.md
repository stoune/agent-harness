---
id: T-WF-10
title: Expose a versioned board snapshot
priority: P1
status: ready
depends_on: [T-WF-02, T-WF-04]
updated: 2026-12-28
summary: Collect cards from every worktree and live claims into one board snapshot.
---

# T-WF-10: Expose a versioned board snapshot

[Specification, section 9](../workflow-implementation.uk.md)

## Goal

- Expose one versioned snapshot of all task cards in one local Git clone.
- Show who works on each task and which tasks wait for the user.

## Non-Goals (Out of Scope)

- Do not write cards, add web dependencies or expose absolute paths.
- Do not read independent or cloud clones.

## Approach & Touched Modules

- Add `board/snapshot.rs` and `agent-ctl board snapshot --json`. Read cards from each linked worktree and claims from Git refs.
- If copies of one card differ, prefer the claim owner worktree, then the selected worktree. Report the difference as a diagnostic.
- Compute the `needs_you` reasons: `blocked`, `local_accepted`, and an expired claim. Include the claim note as the question text.
- If a worktree card is `in_progress` without a claim, show it as unclaimed work. This keeps work visible when a client cannot write Git refs.
- Label worktrees by branch name. Document the command in both references.

## Acceptance Checks

- [ ] Test legacy, custom, empty and partially invalid plans across two worktrees. Include a missing worktree directory.
- [ ] Verify precedence, unclaimed work, expired claims and dependency blockers with fixtures.
- [ ] Verify unknown states and read errors remain visible as diagnostics.
- [ ] Verify the JSON contains no absolute path.
