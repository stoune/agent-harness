---
id: T-WF-14
title: Verify upgrades and mixed version rejection
priority: P1
status: proposed
depends_on: [T-WF-13]
updated: 2026-12-15
summary: Gate agent-ctl v2.0.0 on workflow engine, process board, and upgrade safety.
---

# T-WF-14: Verify upgrades and mixed version rejection

[Specification, section 8](../workflow-implementation.uk.md)

## Goal

- Target CLI release `agent-ctl/v2.0.0` for the completed workflow engine and local process board.
- Ship process selection and migration, managed task transitions, and board reads/writes through the shared workflow core.
- Keep the board opt-in in Copier and reject mixed or partially upgraded state until migration succeeds.
- Release only after the feature cards in sections 4–8 of the [workflow specification](../workflow-implementation.uk.md) and this verification gate pass.

## Non-Goals (Out of Scope)

- Do not run against live projects or publish releases.

## Approach & Touched Modules

- Extend Windows and POSIX E2E suites. Add isolated first-adoption, upgrade, recovery, repeat, removal, and mixed-version fixtures across two worktrees.
- Verify the v2.0.0 CLI and board work offline without an agent client; record package size and timing measurements.

## Acceptance Checks

- [ ] Run both E2E scripts. Verify first adoption, upgrade, recovery, repeat and removal with two worktrees.
- [ ] Reject mixed staged snapshots. Compare legacy CLI output and browser results without any agent.
- [ ] Merge a v1 card into v2. Block writes until plan, preview and confirmed apply restore consistency. Verify the next transition.
- [ ] Confirm process board writes use the shared transition core and Copier leaves the board opt-in.
- [ ] Set and verify the CLI package/tag as `2.0.0` only after all release dependencies pass.
