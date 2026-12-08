# Roadmap — agent-harness

Модульний інструментарій для підключення агентних воркфлоу (`lite` режим: 1 картка в `docs/tasks/<ID>.md` замість окремих `PRD / RFC / ADR`).

> Індекс оновлюється автоматично через `agent-ctl plan sync`. Ключові технічні вибори фіксуються одним рядком у [`docs/decisions.md`](./decisions.md).

<!-- BEGIN GENERATED TASKS -->
| ID | Priority | Status | Depends On | Summary |
|---|---|---|---|---|
| [`T-020`](./tasks/T-020.md) | `P0` | `blocked` (2026-12-10) | — | **Verify Windows client compatibility contract** — Verify Windows client compatibility contract |
| [`T-016`](./tasks/T-016.md) | `P1` | `ready` (2026-12-08) | — | **Improve readability of agent explanations** — Make agent explanations and human-facing documentation understandable in this repository and generated projects. |
| [`T-001`](./tasks/T-001.md) | `P1` | `done` (2026-11-30) | — | **Baseline modular harness and lite workflow** — Implement Copier template, native agent-ctl CLI, global skills, and simplified single-card workflow. |
| [`T-002`](./tasks/T-002.md) | `P1` | `done` (2026-11-30) | — | **Add beginner learning tracks** — Add opt-in tutoring mode and starter curricula for Git, Docker, C, Python, Rust, and Zig. |
| [`T-003`](./tasks/T-003.md) | `P1` | `done` (2026-12-02) | — | **Add opt-in ty Python quality profile** — Add explicit ty checker selection without weakening existing default gates |
| [`T-004`](./tasks/T-004.md) | `P1` | `done` (2026-12-02) | — | **Use worktree-relative commands** — Use worktree-relative commands |
| [`T-005`](./tasks/T-005.md) | `P1` | `done` (2026-12-03) | — | **Project task canvas** — Add a workspace canvas to browse project task cards and update their status. |
| [`T-006`](./tasks/T-006.md) | `P1` | `done` (2026-12-03) | — | **Add pre-push branch allowlist hook** — Add pre-push branch allowlist hook |
| [`T-007`](./tasks/T-007.md) | `P1` | `done` (2026-12-03) | — | **Add minimal OpenCode profile support** — Add minimal OpenCode profile support |
| [`T-008`](./tasks/T-008.md) | `P1` | `done` (2026-12-03) | — | **Document Intel Mac Gemma setup** — Document Intel Mac Gemma setup |
| [`T-009`](./tasks/T-009.md) | `P1` | `done` (2026-12-07) | — | **Generalize documentation language guidance** — Generalize the machine-facing scope and examples in the generated two-layer documentation rules. |
| [`T-010`](./tasks/T-010.md) | `P1` | `done` (2026-12-07) | — | **Respect repository-local Git identities** — Do not treat effective Git identities as a privacy finding when they match repository-local user.name and user.email. |
| [`T-011`](./tasks/T-011.md) | `P1` | `done` (2026-12-08) | — | **Add scoped privacy scanner suppressions** — Allow reasoned region annotations to suppress privacy findings in explicit file spans. |
| [`T-012`](./tasks/T-012.md) | `P1` | `done` (2026-12-08) | — | **Configure Copilot co-author policy** — Let each generated repository control Copilot co-author trailers for future agent commits. |
| [`T-013`](./tasks/T-013.md) | `P1` | `done` (2026-12-08) | — | **Add fingerprinted privacy exceptions** — Suppress one privacy rule for a unique, hashed file fragment without line-number anchors. |
| [`T-014`](./tasks/T-014.md) | `P1` | `done` (2026-12-08) | — | **Request interactive approval for guarded operations** — Offer an opt-in native approval prompt without weakening default denials. |
| [`T-015`](./tasks/T-015.md) | `P1` | `done` (2026-12-08) | — | **Allow guarded Git stash operations** — Allow guarded Git stash operations |
| [`T-017`](./tasks/T-017.md) | `P1` | `done` (2026-12-09) | — | **Add compatible Codex host adapter** — Codex hooks and shared skills verified by native, Windows, and POSIX E2E gates. |
| [`T-018`](./tasks/T-018.md) | `P1` | `done` (2026-12-09) | — | **Use linear feature integration and safe branch cleanup** — Use linear feature integration and safe branch cleanup |
| [`T-019`](./tasks/T-019.md) | `P1` | `done` (2026-12-09) | — | **Add task status filters to project board** — Add task status filters to project board |
| [`T-021`](./tasks/T-021.md) | `P1` | `done` (2026-12-09) | — | **Make privacy exceptions discoverable** — Make privacy exceptions discoverable |
| [`T-022`](./tasks/T-022.md) | `P1` | `done` (2026-12-09) | — | **Unify agent-ctl help** — Unify agent-ctl help |
| [`T-BOARD-001`](./tasks/T-BOARD-001.md) | `P1` | `done` (2026-12-08) | — | **Improve read-write project task board** — Improve the local task canvas with filtering and revision-aware status updates. |
<!-- END GENERATED TASKS -->
