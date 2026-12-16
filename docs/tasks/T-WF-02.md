---
id: T-WF-02
title: Resolve the repository workflow and lock
priority: P1
status: done
depends_on: [T-WF-01]
updated: 2026-12-16
summary: Resolve one active graph from any worktree subdirectory.
---

# T-WF-02: Resolve the repository workflow and lock

[Specification, section 4](../workflow-implementation.uk.md)

## Goal

- Resolve one active graph from any worktree subdirectory.
- Resolve the repository's configured process graph. Keep the Copier-selected `lite`/`standard` baseline; do not infer it from workflow file names or card state.

## Non-Goals (Out of Scope)

- Do not create a missing lock or select an example by name.

## Approach & Touched Modules

- Keep Copier's repository-wide `workflow_mode` (`lite` or `standard`) as the baseline process choice. Resolve the process graph from `.github/harness.toml`.
- Add workflow/resolver.rs and the optional config.rs section. Verify path containment, lock fields and exact bytes. Return diagnostic provenance.

## Acceptance Checks

- [ ] Test absent, partial, mismatched and valid configurations from nested paths.
- [ ] Reject paths outside the worktree. Keep an unselected candidate inactive.
- [ ] Keep the process graph selection separate from the generic card lifecycle.
