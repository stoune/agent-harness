---
id: T-WF-12
title: Route board and canvas writes through the core
priority: P1
status: proposed
depends_on: [T-WF-09, T-WF-11]
updated: 2026-12-15
summary: Use one transition path for CLI, browser and optional canvas.
---

# T-WF-12: Route board and canvas writes through the core

[Specification, section 7](../workflow-implementation.uk.md)

## Goal

- Use one transition path for CLI, browser and optional canvas.

## Non-Goals (Out of Scope)

- Do not accept client file paths. Disable unsupported managed archive actions explicitly.

## Approach & Touched Modules

- Add board snapshot --json and the HTTP transition adapter. Replace direct managed writes in the canvas task store. Share the plan transition service. Document CLI additions in both references.

## Acceptance Checks

- [ ] Race CLI and browser edits. Verify one success, one conflict and fresh read-back.
- [ ] Check denied transitions, request validation and unsupported versions. Retest legacy canvas actions.
