---
id: T-WF-14
title: Verify upgrades and mixed version rejection
priority: P1
status: proposed
depends_on: [T-WF-13]
updated: 2026-12-15
summary: Gate release on upgrade safety and client independence.
---

# T-WF-14: Verify upgrades and mixed version rejection

[Specification, section 8](../workflow-implementation.uk.md)

## Goal

- Gate release on upgrade safety and client independence.

## Non-Goals (Out of Scope)

- Do not run against live projects or publish releases.

## Approach & Touched Modules

- Extend Windows and POSIX harness E2E suites. Add isolated upgrade, recovery and mixed-version fixtures. Record size and timing measurements in the verification guide.

## Acceptance Checks

- [ ] Run both E2E scripts. Verify first adoption, upgrade, recovery, repeat and removal with two worktrees.
- [ ] Reject mixed staged snapshots. Compare legacy CLI output and browser results without any agent.
- [ ] Merge a v1 card into v2. Block writes until plan, preview and confirmed apply restore consistency. Verify the next transition.
