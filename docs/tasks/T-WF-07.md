---
id: T-WF-07
title: Journal and recover migration writes
priority: P1
status: done
depends_on: [T-WF-05]
updated: 2026-12-17
summary: Resume or reverse an interrupted batch of file replacements.
---

# T-WF-07: Journal and recover migration writes

[Specification, section 6](../workflow-implementation.uk.md)

## Goal

- Resume or reverse an interrupted batch of file replacements.

## Non-Goals (Out of Scope)

- Do not choose state mappings or delete recovery data on timeout.

## Approach & Touched Modules

- Add workflow/migration/journal.rs. Persist worktree identity, intent, and before/after bytes before writes. Gate normal writers until verification.
- Use the shared Git-directory lock. Publish journal directories and active markers atomically. Preflight every target before recovery writes.

## Acceptance Checks

- [x] Inject interruption after each replacement. Resume and restore exact bytes.
- [x] Refuse third-version files before writing. Preserve manual edits and name the conflicting path.
- [x] Block normal writers while a journal is pending. Recover when the marker is missing or invalid.

## Verification Note

- Windows E2E was attempted. It stops at the existing Profile A skill-mirror comparison before agent-ctl scenarios. The canonical and mirrored skill sources differ; this task does not change either source.
