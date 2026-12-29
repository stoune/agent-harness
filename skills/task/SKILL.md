---
name: task
description: Adaptive lightweight entry point (/task) that triages requests by size, runs a short 2-3 question interview for features, and creates a 1-Card Spec instead of separate PRD/RFC/ADR files.
metadata:
  version: "2.0.0-alpha.4"
---

# Skill: Adaptive Task Workflow (`/task`)

Invoke this skill when starting any bugfix, refactor, or feature in a `lite`-mode repository (or whenever a developer wants guided planning without `PRD -> RFC -> ADR` ceremony).

## 1. Triage by Size and Risk

Read `AGENTS.md` and classify the request into one of three tracks:

| Track | Condition | Required Artifacts |
|---|---|---|
| **Micro** | `<= 2` files, clear expected behavior, no schema/auth change | **Zero `docs/` files.** Post a 3-line plan in chat (*Goal -> Files -> Check*), implement, and run fast gates. |
| **Feature (`1-Card Spec`)** | `> 2` files, UI change, or behavioral edge cases | **One task card** (`docs/tasks/<ID>.md`) combining Goal, Non-Goals, Approach, and Checks. |
| **High-Risk Escalation** | Changes auth/crypto, production DB migrations, or multi-service API contracts | Warn the user in 2 lines and ask whether to write a focused technical RFC (`/prd-to-rfc`) first. |

## 2. Ask-First Interview (Feature Track)

Before creating a `1-Card Spec` or writing feature code:

1. Identify missing behavioral choices (empty/error states, persistence, scope boundaries).
2. Ask **at most 2–3 plain-language questions** in a single structured prompt (with sensible defaults). Never dump an open-ended questionnaire.
3. Once answered, scaffold the card natively:
   `agent-ctl plan new "<Short feature title>" --priority P1 --sync`
4. Fill the 4 sections of `docs/tasks/<ID>.md` concisely (`<= 35` lines total; follow `docs_language` rules if `.github/instructions/documentation.instructions.md` exists):
   - **Goal:** 1–3 sentences describing what the user sees or gets.
   - **Non-Goals (Out of Scope):** explicit exclusions so implementation does not invent extra menus, settings, or abstractions.
   - **Approach & Touched Modules:** 3–5 bullets naming exact files/layers.
   - **Acceptance Checks:** concrete test and fast-gate commands.
5. Present the card summary and wait for user approval before editing production files (unless the user explicitly asked to implement immediately).

## 3. Lightweight Decision Log (Replacing Separate ADRs)

Whenever a non-obvious library, storage format, or architectural trade-off is chosen during the task:
- Append **one row** to `docs/decisions.md` (`| YYYY-MM-DD | Decision | Rationale | Rejected Alternative |`) instead of creating separate ADR files.

## 4. Implementation & Closure

1. Claim the card (`agent-ctl plan claim <ID> --agent <name>`, with your client name, such as `claude-code` or `codex`), implement the changes within declared module boundaries, and run targeted tests.
2. Run repository fast preflight gates (`.\scripts\Invoke-FastGates.ps1` or `sh ./scripts/fast-gates.sh`).
3. If you need an answer from the user, record it: `agent-ctl plan progress <ID> --status blocked --note "<question>"`.
4. When the work and checks are finished, set `status: local_accepted` in `docs/tasks/<ID>.md`, run `agent-ctl plan sync`, and release the claim (`agent-ctl plan release <ID>`). Set `done` only when the user accepts the result.
