---
id: T-WF-13
title: Ship opt in workflow and board templates
priority: P1
status: proposed
depends_on: [T-WF-12]
updated: 2026-12-15
summary: Offer independent workflow and board installation choices.
---

# T-WF-13: Ship opt in workflow and board templates

[Specification, section 4](../workflow-implementation.uk.md)

## Goal

- Offer independent workflow and board installation choices.

## Non-Goals (Out of Scope)

- Do not overwrite active pins, custom definitions or cards. Do not change learn behavior.

## Approach & Touched Modules

- Update copier.yml, template configuration, versioned examples and setup guides. Keep the board off by default. Generate a consistent fresh selection. Stage upgrade candidates separately.

## Acceptance Checks

- [ ] Render all four on/off combinations without Copilot. Verify the CLI-only dependency set.
- [ ] Update a customized project twice. Verify the active graph, lock and user edits remain unchanged.
