---
id: T-WF-06
title: Plan and preview workflow migrations
priority: P1
status: proposed
depends_on: [T-WF-02, T-WF-04, T-WF-15]
updated: 2026-12-17
summary: Preview a deterministic migration before any project write.
---

# T-WF-06: Plan and preview workflow migrations

[Specification, section 6](../workflow-implementation.uk.md)

## Goal

- Preview a deterministic migration before any project write.

## Non-Goals (Out of Scope)

- Do not change cards, archives, selector or lock.

## Approach & Touched Modules

- Add workflow/migration/plan.rs. Inventory all plans and source hashes. Map compatible IDs and explicit overrides. Generate a reviewable diff and plan digest.

## Acceptance Checks

- [ ] Compare repeated previews byte for byte. Test first adoption and explicit removal.
- [ ] Block ambiguous in_progress mappings, deleted states and unapproved closure changes.
- [ ] Plan mixed inputs against the active lock. Resolve each prior definition by digest. Reject missing originals.
