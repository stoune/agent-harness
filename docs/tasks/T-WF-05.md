---
id: T-WF-05
title: Coordinate revision checked file writes
priority: P1
status: done
depends_on: [T-028]
updated: 2026-12-16
summary: Prevent lost updates between cooperating writers.
---

# T-WF-05: Coordinate revision checked file writes

[Specification, section 5](../workflow-implementation.uk.md)

## Goal

- Prevent lost updates between cooperating writers.

## Non-Goals (Out of Scope)

- Do not use claims or the committed workflow lock as mutual exclusion.

## Approach & Touched Modules

- Add a shared write coordinator in workflow/write.rs. Scope exclusion to the Git common directory. Recheck expected bytes under the lock. Replace and read back one file.

## Acceptance Checks

- [x] Race two processes with one expected revision. Verify one success and one conflict.
- [x] Test linked worktrees, interrupted ownership and preservation of unrelated edits.
