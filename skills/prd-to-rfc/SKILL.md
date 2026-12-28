---
name: prd-to-rfc
description: Turn an approved PRD or product requirement into a reviewed technical RFC and sharded execution task cards.
metadata:
  version: "2.0.0-alpha.1"
---

# Skill: Approved PRD to RFC (`/prd-to-rfc`)

Invoke this skill after a PRD is approved (or when a user requests a technical architecture proposal for a multi-slice feature) to create a reviewable engineering RFC without redefining approved product behavior.

## Procedure

1. **Verify the product contract.** Read `AGENTS.md`, the approved PRD, and active roadmap (`docs/roadmap.md` if sharded roadmap is enabled). If product requirements have unresolved behavioral ambiguities, ask one concise question before proposing implementation.
2. **Inspect existing architecture.** Locate integration boundaries, existing helpers, and uncommitted work. Distinguish verified facts about current code from proposed changes.
3. **Write a focused RFC (`docs/rfcs/RFC-<slug>.md`).** Follow repository `docs_language` prose rules if `.github/instructions/documentation.instructions.md` exists. Label status `Proposed` until accepted and cover:
   - **Context, Goals, and Non-Goals** (link PRD requirement IDs instead of copying PRD prose)
   - **Options Considered and Recommended Architecture**
   - **Component Boundaries and Data / State Contracts** (use tables and Mermaid diagrams over long prose)
   - **Failure Modes, Security, Rollout, and Verification**
4. **Trace into sharded task cards.** Once the approach is accepted (or if task decomposition was requested), create file-disjoint task cards under `docs/tasks/<ID>.md` (`id`, `title`, `priority`, `status`, `depends_on`, `updated`, `summary`) and run `agent-ctl plan sync` + `agent-ctl plan validate`.
5. **Keep RFC accurate during implementation.** Record approved deviations, exact verification commands/results, and any remaining visual or integration gates before marking the RFC `Implemented`.
