---
id: T-WF-09
title: Enforce managed task operations
priority: P1
status: proposed
depends_on: [T-WF-08]
updated: 2026-12-15
summary: Enforce transitions behind compatible plan commands.
---

# T-WF-09: Enforce managed task operations

[Specification, section 5](../workflow-implementation.uk.md)

## Goal

- Enforce transitions behind compatible plan commands.

## Non-Goals (Out of Scope)

- Do not advance cards on claim, progress or release. Do not change unrelated commands.

## Approach & Touched Modules

- Integrate plan.rs, cli.rs, help and both references. Add doctor, verbose provenance and plan transition. Validate staged snapshots separately. Gate managed writes on consistency and recovery state.

## Acceptance Checks

- [ ] Compare legacy stdout and exit codes. Check verbose stderr, explicit initial status and staged-only changes.
- [ ] Reject stale or denied writes without mutation. Report index failure after a successful card write.
