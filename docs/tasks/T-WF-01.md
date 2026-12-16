---
id: T-WF-01
title: Extract typed graph operations
priority: P1
status: done
depends_on: [T-028]
updated: 2026-12-16
summary: Share typed workflow results across adapters.
---

# T-WF-01: Extract typed graph operations

[Specification, section 3](../workflow-implementation.uk.md)

## Goal

- Share typed workflow results across adapters.

## Non-Goals (Out of Scope)

- Keep schema 1 and explicit file commands. Do not change persistence.

## Approach & Touched Modules

- Extract graph validation and edge evaluation from workflow.rs. Return typed errors and allowed targets.

## Acceptance Checks

- [x] Compare existing validate, show, start, status and transition behavior.
- [x] Test an allowed cycle, an invalid target and an unreachable state.
