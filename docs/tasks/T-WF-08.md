---
id: T-WF-08
title: Apply confirmed workflow migrations
priority: P1
status: proposed
depends_on: [T-WF-06, T-WF-07]
updated: 2026-12-15
summary: Apply only the exact migration the user confirmed.
---

# T-WF-08: Apply confirmed workflow migrations

[Specification, section 6](../workflow-implementation.uk.md)

## Goal

- Apply only the exact migration the user confirmed.

## Non-Goals (Out of Scope)

- Do not auto-commit or activate a candidate on template update.

## Approach & Touched Modules

- Wire plan, preview, apply and recover in workflow/migration.rs and CLI help. Rebuild the plan under exclusion. Verify claims and input membership. Publish lock last. Update both references.

## Acceptance Checks

- [ ] Reject stale confirmation, added cards and active affected claims before writing.
- [ ] Verify final hashes, index consistency, recovery after interruption and a no-op repeat.
