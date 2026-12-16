---
id: T-WF-07
title: Journal and recover migration writes
priority: P1
status: proposed
depends_on: [T-WF-05]
updated: 2026-12-15
summary: Resume or reverse an interrupted batch of file replacements.
---

# T-WF-07: Journal and recover migration writes

[Specification, section 6](../workflow-implementation.uk.md)

## Goal

- Resume or reverse an interrupted batch of file replacements.

## Non-Goals (Out of Scope)

- Do not choose state mappings or delete recovery data on timeout.

## Approach & Touched Modules

- Add workflow/migration/journal.rs. Save worktree identity, intent and before/after bytes before writing. Gate normal writers until verification.

## Acceptance Checks

- [ ] Inject failure at each replacement. Test resume and restore against exact hashes.
- [ ] Stop on a third file version. Preserve external edits and report the affected path.
