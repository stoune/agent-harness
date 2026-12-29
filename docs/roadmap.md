# Roadmap — agent-harness

Модульний інструментарій для підключення агентних воркфлоу (`lite` режим: 1 картка в `docs/tasks/<ID>.md` замість окремих `PRD / RFC / ADR`).

> Індекс оновлюється автоматично через `agent-ctl plan sync`. Ключові технічні вибори фіксуються одним рядком у [`docs/decisions.md`](./decisions.md).

<!-- BEGIN GENERATED TASKS -->
| ID | Priority | Status | Depends On | Summary |
|---|---|---|---|---|
| [`T-020`](./tasks/T-020.md) | `P0` | `blocked` (2026-12-10) | — | **Verify Windows client compatibility contract** — Verify Windows client compatibility contract |
| [`T-029`](./tasks/T-029.md) | `P1` | `ready` (2026-12-20) | — | **Reserve task IDs across linked worktrees** — Reserve task IDs across linked worktrees |
| [`T-WF-06`](./tasks/T-WF-06.md) | `P1` | `proposed` (2026-12-17) | `T-WF-02`, `T-WF-04`, `T-WF-15` | **Plan and preview workflow migrations** — Preview a deterministic migration before any project write. |
| [`T-WF-08`](./tasks/T-WF-08.md) | `P1` | `proposed` (2026-12-15) | `T-WF-06`, `T-WF-07` | **Apply confirmed workflow migrations** — Apply only the exact migration the user confirmed. |
| [`T-WF-09`](./tasks/T-WF-09.md) | `P1` | `proposed` (2026-12-15) | `T-WF-08` | **Enforce managed task operations** — Enforce transitions behind compatible plan commands. |
| [`T-WF-12`](./tasks/T-WF-12.md) | `P1` | `proposed` (2026-12-28) | `T-WF-09`, `T-WF-11` | **Route board and canvas writes through the core** — Use one transition path for CLI, browser and optional canvas. |
| [`T-WF-13`](./tasks/T-WF-13.md) | `P1` | `proposed` (2026-12-28) | `T-WF-11`, `T-WF-16`, `T-WF-17`, `T-WF-18` | **Ship the opt in board and release 2.0.0** — Offer the read only board in Copier and gate the first 2.x release. |
| [`T-WF-14`](./tasks/T-WF-14.md) | `P1` | `proposed` (2026-12-28) | `T-WF-12`, `T-WF-13` | **Verify upgrades and mixed version rejection** — Gate the later 2.x release with workflow templates, migration and board writes. |
| [`T-WF-17`](./tasks/T-WF-17.md) | `P1` | `proposed` (2026-12-28) | `T-WF-11` | **Group tasks by change and track PRD state** — Link tasks to a finite change and keep feature PRDs permanent. |
| [`T-WF-18`](./tasks/T-WF-18.md) | `P1` | `proposed` (2026-12-28) | `T-WF-17` | **Accept and archive finished tasks from the CLI** — Let the user accept a result and move finished cards out of the active folder. |
| [`T-WF-10`](./tasks/T-WF-10.md) | `P1` | `local_accepted` (2026-12-28) | `T-WF-02`, `T-WF-04` | **Expose a versioned board snapshot** — Collect cards from every worktree and live claims into one board snapshot. |
| [`T-WF-11`](./tasks/T-WF-11.md) | `P1` | `local_accepted` (2026-12-28) | `T-WF-10` | **Serve a local read only board** — Show what waits for the user, what is in progress and what is next in a browser. |
| [`T-WF-16`](./tasks/T-WF-16.md) | `P1` | `local_accepted` (2026-12-29) | — | **Record the agent in claims and enable claims for Codex** — Keep claims in Git refs, store the agent name and make claims work from Codex. |
| [`T-002`](./tasks/T-002.md) | `P1` | `done` (2026-11-30) | — | **Add beginner learning tracks** — Add opt-in tutoring mode and starter curricula for Git, Docker, C, Python, Rust, and Zig. |
| [`T-007`](./tasks/T-007.md) | `P1` | `done` (2026-12-03) | — | **Add minimal OpenCode profile support** — Add minimal OpenCode profile support |
| [`T-008`](./tasks/T-008.md) | `P1` | `done` (2026-12-03) | — | **Document Intel Mac Gemma setup** — Document Intel Mac Gemma setup |
| [`T-009`](./tasks/T-009.md) | `P1` | `done` (2026-12-07) | — | **Generalize documentation language guidance** — Generalize the machine-facing scope and examples in the generated two-layer documentation rules. |
| [`T-010`](./tasks/T-010.md) | `P1` | `done` (2026-12-07) | — | **Respect repository-local Git identities** — Do not treat effective Git identities as a privacy finding when they match repository-local user.name and user.email. |
| [`T-011`](./tasks/T-011.md) | `P1` | `done` (2026-12-08) | — | **Add scoped privacy scanner suppressions** — Allow reasoned region annotations to suppress privacy findings in explicit file spans. |
| [`T-012`](./tasks/T-012.md) | `P1` | `done` (2026-12-08) | — | **Configure Copilot co-author policy** — Let each generated repository control Copilot co-author trailers for future agent commits. |
| [`T-013`](./tasks/T-013.md) | `P1` | `done` (2026-12-08) | — | **Add fingerprinted privacy exceptions** — Suppress one privacy rule for a unique, hashed file fragment without line-number anchors. |
| [`T-014`](./tasks/T-014.md) | `P1` | `done` (2026-12-08) | — | **Request interactive approval for guarded operations** — Offer an opt-in native approval prompt without weakening default denials. |
| [`T-015`](./tasks/T-015.md) | `P1` | `done` (2026-12-08) | — | **Allow guarded Git stash operations** — Allow guarded Git stash operations |
| [`T-016`](./tasks/T-016.md) | `P1` | `done` (2026-12-15) | — | **Improve readability of agent explanations** — Make agent explanations and human-facing documentation understandable in this repository and generated projects. |
| [`T-017`](./tasks/T-017.md) | `P1` | `done` (2026-12-09) | — | **Add compatible Codex host adapter** — Codex hooks and shared skills verified by native, Windows, and POSIX E2E gates. |
| [`T-018`](./tasks/T-018.md) | `P1` | `done` (2026-12-09) | — | **Use linear feature integration and safe branch cleanup** — Use linear feature integration and safe branch cleanup |
| [`T-019`](./tasks/T-019.md) | `P1` | `done` (2026-12-09) | — | **Add task status filters to project board** — Add task status filters to project board |
| [`T-021`](./tasks/T-021.md) | `P1` | `done` (2026-12-09) | — | **Make privacy exceptions discoverable** — Make privacy exceptions discoverable |
| [`T-022`](./tasks/T-022.md) | `P1` | `done` (2026-12-09) | — | **Unify agent-ctl help** — Unify agent-ctl help |
| [`T-023`](./tasks/T-023.md) | `P1` | `done` (2026-12-11) | — | **Prevent archived task ID reuse and preserve archive integrity** — Prevent archived task ID reuse and preserve archive integrity |
| [`T-024`](./tasks/T-024.md) | `P1` | `done` (2026-12-10) | — | **Refresh visual presentation** — Apply a high-contrast monochrome visual style while preserving existing interactions. |
| [`T-025`](./tasks/T-025.md) | `P1` | `done` (2026-12-14) | — | **Implement decision journal and migration** — Implement decision journal and migration |
| [`T-026`](./tasks/T-026.md) | `P1` | `done` (2026-12-14) | — | **Run template Tach checks through uv** — Run template Tach checks through uv |
| [`T-027`](./tasks/T-027.md) | `P1` | `done` (2026-12-15) | — | **Validate declarative workflow definitions** — Validate declarative workflow definitions |
| [`T-028`](./tasks/T-028.md) | `P1` | `done` (2026-12-15) | — | **Execute declared workflow transitions** — Persist and enforce workflow-instance transitions. |
| [`T-030`](./tasks/T-030.md) | `P1` | `done` (2026-12-23) | — | **Allow approved tag and hotfix pushes** — Allow exact-approved tags and hotfix branches through pre-push |
| [`T-031`](./tasks/T-031.md) | `P1` | `done` (2026-12-27) | — | **Add OpenCode permission guardrails** — Add native OpenCode permissions and subdirectory skill discovery |
| [`T-032`](./tasks/T-032.md) | `P1` | `done` (2026-12-27) | — | **Allow plain switches to main and sandboxed claims** — Let agents work on main when asked and claim tasks from the Codex sandbox |
| [`T-033`](./tasks/T-033.md) | `P1` | `done` (2026-12-27) | — | **Add Claude Code skills and stabilize tests** — Generate Claude Code skills and startup context, and remove environment-dependent test failures |
| [`T-034`](./tasks/T-034.md) | `P1` | `done` (2026-12-28) | — | **Extend co-author policy to common agents** — Let each repository control the co-author trailers of Claude Code, Codex, Cursor, and Aider, not only Copilot. |
| [`T-BOARD-001`](./tasks/T-BOARD-001.md) | `P1` | `done` (2026-12-08) | — | **Improve read-write project task board** — Improve the local task canvas with filtering and revision-aware status updates. |
| [`T-WF-01`](./tasks/T-WF-01.md) | `P1` | `done` (2026-12-16) | `T-028` | **Extract typed graph operations** — Share typed workflow results across adapters. |
| [`T-WF-02`](./tasks/T-WF-02.md) | `P1` | `done` (2026-12-16) | `T-WF-01` | **Resolve the repository workflow and lock** — Resolve one active graph from any worktree subdirectory. |
| [`T-WF-03`](./tasks/T-WF-03.md) | `P1` | `done` (2026-12-16) | `T-WF-01` | **Define customizable card states and guards** — Allow custom card states and explicit transition conditions. |
| [`T-WF-04`](./tasks/T-WF-04.md) | `P1` | `done` (2026-12-16) | `T-WF-03` | **Bind card state and project legacy status** — Keep one authoritative state in each managed card. |
| [`T-WF-05`](./tasks/T-WF-05.md) | `P1` | `done` (2026-12-16) | `T-028` | **Coordinate revision checked file writes** — Prevent lost updates between cooperating writers. |
| [`T-WF-07`](./tasks/T-WF-07.md) | `P1` | `done` (2026-12-17) | `T-WF-05` | **Journal and recover migration writes** — Resume or reverse an interrupted batch of file replacements. |
| [`T-WF-15`](./tasks/T-WF-15.md) | `P1` | `done` (2026-12-17) | `T-WF-03`, `T-WF-04` | **Resolve the optional card workflow and lock** — Select one card lifecycle independently from the process workflow. |
<!-- END GENERATED TASKS -->
