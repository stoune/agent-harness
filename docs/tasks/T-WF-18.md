---
id: T-WF-18
title: Accept and archive finished tasks from the CLI
priority: P1
status: proposed
depends_on: [T-WF-17]
updated: 2026-12-28
summary: Let the user accept a result and move finished cards out of the active folder.
---

# T-WF-18: Accept and archive finished tasks from the CLI

[Specification, section 9](../workflow-implementation.uk.md)

## Goal

- Accept a finished task with one command.
- Move accepted cards of a closed change to the archive with one command.

## Non-Goals (Out of Scope)

- Do not archive automatically or change Git history.
- Do not let the command support managed workflow cards before T-WF-09 (managed task operations).

## Approach & Touched Modules

- Add `agent-ctl plan accept <ID>` and `agent-ctl plan archive <ID> | --change <slug>`. Check the card revision before a write.
- Archive to `docs/archive/tasks/` and refuse cards that are not `done` or have an active claim. Preserve links and card bytes.
- Show the matching command on the board card.
- Update both references.

## Acceptance Checks

- [ ] Reject stale, claimed and unfinished cards without a write.
- [ ] Verify that archived dependencies stay satisfied and archived IDs cannot be reused.
- [ ] After user approval, archive the completed cards of this repository and compare the counts.
