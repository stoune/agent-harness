---
id: T-WF-14
title: Verify upgrades and mixed version rejection
priority: P1
status: proposed
depends_on: [T-WF-12, T-WF-13]
updated: 2026-12-28
summary: Gate the later 2.x release with workflow templates, migration and board writes.
---

# T-WF-14: Verify upgrades and mixed version rejection

[Specification, section 8](../workflow-implementation.uk.md)

## Goal

- Target a 2.x release after 2.0.0. T-WF-13 (read only board release) ships 2.0.0 first.
- Offer workflow selection in Copier without overwriting active pins, custom definitions or cards.
- Ship process selection and migration, managed task transitions, and board reads/writes through the shared workflow core.
- Reject mixed or partially upgraded state until migration succeeds.
- Release only after the feature cards in sections 4–8 of the [workflow specification](../workflow-implementation.uk.md) and this verification gate pass.

## Non-Goals (Out of Scope)

- Do not run against live projects or publish releases.

## Approach & Touched Modules

- Extend Windows and POSIX E2E suites. Add isolated first-adoption, upgrade, recovery, repeat, removal, and mixed-version fixtures across two worktrees.
- Verify the CLI and board work offline without an agent client; record package size and timing measurements.

## Acceptance Checks

- [ ] Run both E2E scripts. Verify first adoption, upgrade, recovery, repeat and removal with two worktrees.
- [ ] Reject mixed staged snapshots. Compare legacy CLI output and browser results without any agent.
- [ ] Merge a v1 card into v2. Block writes until plan, preview and confirmed apply restore consistency. Verify the next transition.
- [ ] Confirm process board writes use the shared transition core and Copier leaves the board opt-in.
- [ ] Update a customized project twice. Verify the active graph, lock and user edits remain unchanged.
- [ ] Set the release version only after all release dependencies pass.
