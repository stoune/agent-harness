---
id: T-WF-03
title: Define customizable card states and guards
priority: P1
status: in_progress
depends_on: [T-WF-01]
updated: 2026-12-16
summary: Allow custom card states and explicit transition conditions.
---

# T-WF-03: Define customizable card states and guards

[Specification, section 4](../workflow-implementation.uk.md)

## Goal

- Allow custom card states and explicit transition conditions.

## Non-Goals (Out of Scope)

- Do not execute steps or infer approval. Keep schema 1 separate.

## Approach & Touched Modules

- Add workflow/card_graph.rs and a schema 2 example under docs/workflows. Validate status mappings. Evaluate dependencies_done against supplied facts.

## Acceptance Checks

- [ ] Add review and a return edge without changing Rust code.
- [ ] Include a blocked state with a valid pause/resume path in the simple card graph.
- [ ] Keep dependency-blocked queued cards in the queue and expose the blocking reason.
- [ ] Reject unknown conditions, invalid category mappings and unresolved dependencies.
