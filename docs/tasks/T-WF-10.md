---
id: T-WF-10
title: Expose a versioned board snapshot
priority: P1
status: proposed
depends_on: [T-WF-02, T-WF-04]
updated: 2026-12-15
summary: Expose one versioned snapshot for list and board views.
---

# T-WF-10: Expose a versioned board snapshot

[Specification, section 7](../workflow-implementation.uk.md)

## Goal

- Expose one versioned snapshot for list and board views.

## Non-Goals (Out of Scope)

- Do not add web dependencies or expose machine-specific paths.

## Approach & Touched Modules

- Add board/snapshot.rs and contract fixtures. Project all plans, columns, revisions, actions, blockers, claims and diagnostics. Return typed data for CLI and HTTP adapters.

## Acceptance Checks

- [ ] Test legacy, custom, empty and partially invalid plans. Include empty columns.
- [ ] Verify unknown states remain visible as diagnostics. Suppress writes on incomplete reads.
