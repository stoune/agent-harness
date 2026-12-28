---
id: T-WF-11
title: Serve a local read only board
priority: P1
status: local_accepted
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

- Add `agent-ctl board serve [--port <N>] [--no-open]` and embed the page in the binary. Serve on loopback only and accept only GET requests.
- Use the standard library for HTTP. Do not add an HTTP crate or a web framework.
- Require a random key for each run on every data request. Check Host and Origin.
- Return the last snapshot at once and refresh it in the background. Never build two snapshots at the same time.
- Show the columns "Needs you", "In progress" and "Next". Show title, agent or worktree branch, last check and blocker on each card.
- Hide completed cards by default. Limit "Next" to five ready cards with a link to the full list. Poll every five seconds while the page is visible.
- Add text search, card details and keyboard navigation. Show Ukrainian or English text by browser language.
- Add the global skill `skills/board/SKILL.md` so that agents can open the board or report it in chat. Do not add an MCP tool.

## Acceptance Checks

- [x] Open the board offline without an agent client. Compare visible cards and blockers with snapshot fixtures.
- [x] Verify that a claim in another worktree appears after refresh.
- [x] Test session access, Host and Origin checks, text rendering, load errors and keyboard-only navigation.
- [x] Verify that both installers copy the skill and that an agent opens the board with it.
- [ ] Try the board on this repository for one week before starting T-WF-09 (managed task operations).
