---
id: T-WF-11
title: Serve a local read only board
priority: P1
status: proposed
depends_on: [T-WF-10]
updated: 2026-12-15
summary: Browse tasks locally without an agent client.
---

# T-WF-11: Serve a local read only board

[Specification, section 7](../workflow-implementation.uk.md)

## Goal

- Browse tasks locally without an agent client.

## Non-Goals (Out of Scope)

- Do not expose writes, launch agents or require remote assets.

## Approach & Touched Modules

- Build the optional board server and local assets outside the core CLI. Serve the snapshot on loopback. Add list, board, filters, details and keyboard navigation.

## Acceptance Checks

- [ ] Open both views offline without an SDK. Compare visible IDs and blockers with snapshot fixtures.
- [ ] Test session access, origin checks, text rendering, load errors and keyboard-only navigation.
