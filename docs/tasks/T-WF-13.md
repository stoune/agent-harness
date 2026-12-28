---
id: T-WF-13
title: Ship the opt in board and release 2.0.0
priority: P1
status: proposed
depends_on: [T-WF-11, T-WF-16, T-WF-17, T-WF-18]
updated: 2026-12-28
summary: Offer the read only board in Copier and gate the first 2.x release.
---

# T-WF-13: Ship the opt in board and release 2.0.0

[Specification, section 9](../workflow-implementation.uk.md)

## Goal

- Offer the board to other repositories as an option that is off by default.
- Release the template as `v2.0.0` and the CLI as `agent-ctl/v2.0.0` with the read only board.

## Non-Goals (Out of Scope)

- Do not ship workflow selection, migration or board writes. T-WF-14 (upgrades and workflow templates) covers them.
- Do not publish without explicit user approval.

## Approach & Touched Modules

- Update `copier.yml`, template configuration and setup guides. Pin the minimum compatible CLI version.
- With the board on, tell agents in the generated `AGENTS.md` how to open it. Ship the `board` skill with the template.
- Integrate current `main` into the 2.x line before the release.
- Extend Windows and POSIX E2E suites with board on and off, without Copilot.
- Describe the claim schema change and the skipped 1.x series in the release notes.

## Acceptance Checks

- [ ] Render the board on and off. Verify that the off option adds no dependency.
- [ ] Update a customized project twice. Verify that user edits remain unchanged.
- [ ] Run both E2E scripts from a clean worktree.
- [ ] Set both versions to 2.0.0 only after all dependencies pass.
