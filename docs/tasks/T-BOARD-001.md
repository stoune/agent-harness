---
id: T-BOARD-001
title: Improve read-write project task board
priority: P1
status: done
depends_on: []
updated: 2026-12-08
summary: Improve the local task canvas with filtering and revision-aware status updates.
---

# T-BOARD-001: Improve read-write project task board

## Goal

- Browse task cards and change their status locally without an LLM call.
- Hide completed cards by default and expose conflicts and read errors.

## Non-Goals (Out of Scope)

- Exclude card creation, text editing, archive, claims, CLI, template, and source changes.

## Approach & Touched Modules

- Update the repository-local canvas page, task store, and HTTP adapter.
- Preserve the canvas action contract and the Markdown source of truth.
- Check the full file revision for board writes; preserve card contents.
- Document refresh behavior and concurrency limits in the repository README files.

## Acceptance Checks

- [x] Run `node --test .github/extensions/agent-harness-project-tasks/*.test.mjs`.
- [x] Run `node --check` on the extension modules.
- [x] Run `agent-ctl plan validate`.
- [x] Verify the board and conflict feedback in a browser.
- Fast preflight scripts are not present in this repository.
