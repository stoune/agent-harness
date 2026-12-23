---
id: T-WF-15
title: Resolve the optional card workflow and lock
priority: P1
status: done
depends_on: [T-WF-03, T-WF-04]
updated: 2026-12-17
summary: Select one card lifecycle independently from the process workflow.
---

# T-WF-15: Resolve the optional card workflow and lock

## Goal

- Select one card lifecycle independently from the process workflow.
- Allow repositories to use the task board without configuring a process graph.

## Non-Goals (Out of Scope)

- Do not change process workflow selection or its existing lock.
- Do not migrate card bindings or write task cards.

## Approach & Touched Modules

- Add an optional top-level `[card_workflow]` selector and `.github/card-workflow.lock`.
- Add a strict card resolver for schema 2 with path containment and exact-byte SHA-256 checks.
- Keep process and card resolution independent. Reject partial config/lock pairs without fallback.
- Update the workflow specification and canonical CLI/config references.

## Acceptance Checks

- [x] Resolve no workflow, process-only, card-only, and both workflows.
- [x] Reject partial pairs, invalid schemas, path escapes, mismatched locks, and malformed sibling selectors.
- [x] Run agent-ctl tests, Clippy, formatting, and plan validation.

## Verification Note

- Windows E2E was attempted. It stops at the existing Profile A skill-mirror comparison before agent-ctl scenarios.
