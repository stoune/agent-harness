---
id: T-WF-11
title: Serve a local read only board
priority: P1
status: proposed
depends_on: [T-WF-10]
updated: 2026-12-28
summary: Show what waits for the user, what is in progress and what is next in a browser.
---

# T-WF-11: Serve a local read only board

[Specification, section 9](../workflow-implementation.uk.md)

## Goal

- Open a local page that answers three questions: what waits for the user, what runs now, what is next.
- Work without Copilot or another agent client.

## Non-Goals (Out of Scope)

- Do not write cards, launch agents or load remote assets.
- Do not replace the existing Copilot canvas in this task.

## Approach & Touched Modules

- Build the optional board server and local assets outside the core CLI. Serve the snapshot on loopback only.
- Show the columns "Needs you", "In progress" and "Next". Show title, agent or worktree branch, last check and blocker on each card.
- Hide completed cards by default. Limit "Next" to five ready cards with a link to the full list. Refresh by polling the snapshot.
- Add text search, card details and keyboard navigation.

## Acceptance Checks

- [ ] Open the board offline without an agent client. Compare visible cards and blockers with snapshot fixtures.
- [ ] Verify that a claim in another worktree appears after refresh.
- [ ] Test session access, Host and Origin checks, text rendering, load errors and keyboard-only navigation.
- [ ] Try the board on this repository for one week before starting T-WF-09 (managed task operations).
