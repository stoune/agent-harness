---
id: T-WF-04
title: Bind card state and project legacy status
priority: P1
status: proposed
depends_on: [T-WF-03]
updated: 2026-12-15
summary: Keep one authoritative state in each managed card.
---

# T-WF-04: Bind card state and project legacy status

[Specification, section 5](../workflow-implementation.uk.md)

## Goal

- Keep one authoritative state in each managed card.

## Non-Goals (Out of Scope)

- Do not create per-card TOML instances or change legacy dependency behavior.

## Approach & Touched Modules

- Extend plan.rs frontmatter handling and add plan/card_binding.rs. Preserve unrelated bytes. Derive status from the exact state. Resolve dependency facts across plans and archives.

## Acceptance Checks

- [ ] Round-trip a card with comments and extra fields. Reject duplicate keys and inconsistent bindings.
- [ ] Distinguish two active states with one status. Reject missing or ambiguous dependencies.
