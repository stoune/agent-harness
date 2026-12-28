---
id: T-WF-17
title: Group tasks by change and track PRD state
priority: P1
status: proposed
depends_on: [T-WF-11]
updated: 2026-12-28
summary: Link tasks to a finite change and keep feature PRDs permanent.
---

# T-WF-17: Group tasks by change and track PRD state

[Specification, section 9](../workflow-implementation.uk.md)

## Goal

- Collapse the tasks of one change into one board row with progress.
- Show the state of a feature PRD. A PRD never becomes `done`.

## Non-Goals (Out of Scope)

- Do not require a change or PRD for a single small task.
- Do not add a workflow engine for documents or close a change automatically.

## Approach & Touched Modules

- Add an optional `change: <slug>` field to task cards.
- Store a change in `docs/changes/<slug>.md` with `title`, `status` (`proposed`, `agreed`, `done`, `dropped`) and an optional `prd` path. Derive "in progress" from its cards.
- Add one `status` field to PRD files: `draft`, `active`, `under_review`, `retired`.
- Extend `plan validate`, the snapshot and the board. Update `prd-to-rfc` and `stitch-mockup-to-prd` skills and both references.

## Acceptance Checks

- [ ] Verify that cards without a change behave as before.
- [ ] Reject a missing change, a missing PRD path and unknown states.
- [ ] Group the workflow engine cards of this repository under one change and check the progress count on the board.
