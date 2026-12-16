# Roadmap — agent-harness

Модульний інструментарій для підключення агентних воркфлоу (`lite` режим: 1 картка в `docs/tasks/<ID>.md` замість окремих `PRD / RFC / ADR`).

> Індекс оновлюється автоматично через `agent-ctl plan sync`. Ключові технічні вибори фіксуються одним рядком у [`docs/decisions.md`](./decisions.md).

<!-- BEGIN GENERATED TASKS -->
| ID | Priority | Status | Depends On | Summary |
|---|---|---|---|---|
| [`T-020`](./tasks/T-020.md) | `P0` | `blocked` (2026-12-10) | — | **Verify Windows client compatibility contract** — Verify Windows client compatibility contract |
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
| [`T-WF-02`](./tasks/T-WF-02.md) | `P1` | `done` (2026-12-16) | `T-WF-01` | **Resolve the repository workflow and lock** — Resolve one active graph from any worktree subdirectory. |
<!-- END GENERATED TASKS -->
