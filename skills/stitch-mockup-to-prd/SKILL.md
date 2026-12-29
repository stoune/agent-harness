---
name: stitch-mockup-to-prd
description: Turn a Google Stitch export or UI mockup into a plain-language PRD with extracted assets, visual gap tables, Stitch prompt guardrails, and onion-skin acceptance criteria.
metadata:
  version: "2.0.0-alpha.4"
---

# Skill: Stitch / UI Mockup to PRD (`/stitch-mockup-to-prd`)

Invoke this skill when the user asks to analyze a UI mockup, turn a Google Stitch export into product requirements, extract clean SVG/screen assets from a Stitch archive, or explain why a running UI diverges from an approved design.

## 1. Mockup-to-PRD Procedure

1. **Locate authoritative sources.** Read `AGENTS.md` and existing product specs/roadmaps first. Search workspace and user-provided files for screenshots, Stitch `code.html` / `screen.png` exports, and related vector assets. Do not assume the first file found is the approved design.
2. **Rank decisions strictly:**
   - `1.` Explicit user decisions in the active conversation
   - `2.` Accepted PRD
   - `3.` Latest approved mockup
   - Older code, generated placeholder copy, and stale docs never override higher-ranked sources.
3. **Select and justify the reference.** Pick the most authoritative, complete mockup for the target surface. Note briefly why close alternatives were excluded. Never delete candidate files during selection.
4. **Inspect the complete surface.** Record layout hierarchy, component order, proportions, typography, color tokens, interactive states (`default`, `hover/pressed`, `loading`, `empty`, `error`, `disabled`), and motion. Do not invent features from decorative background art.
5. **Separate placeholder copy from real state.** Treat sample numbers, names, timestamps, and mock statuses as placeholders unless backed by a real data source. Specify exact fallback UI when data is empty or unavailable.
6. **Compare against the current UI (if one exists).** Build a concise comparison table:

   | Design Reference | Observed UI | Decision (`match` / `change` / `intentional diff` / `unresolved`) |
   |---|---|---|
   | Compact header action link | Full-width primary button + two extra icons | Change to compact link; remove extra unapproved icons |

7. **Write a user-facing PRD (`docs/prd/UI-<slug>.md`).** Follow repository `docs_language` rules if `.github/instructions/documentation.instructions.md` is present. Keep sentences short and user-centric:
   - Prefer *"Clicking the status icon opens or closes the compact panel"* over *"Toggle popup visibility flag on click handler."*
   - Include an explicit **Exclusions** list so implementation does not invent unapproved menus, settings, or buttons.
   - Assign stable requirement IDs (`UI-01`, `UI-02`, ...) and link only those IDs from the owning roadmap (`docs/tasks/<ID>.md` + `agent-ctl plan sync`).
8. **Store approved reference assets predictably.** Copy selected assets under `docs/designs/<feature-slug>/` (`approved-reference.png`, `editable-source.html`, `design-notes.md`) and embed `![Description](./relative/path.png)` directly in the PRD. Never delete or modify the user's original archive without explicit confirmation.
9. **Keep PRD separate from technical RFC.** Stop after PRD review unless implementation was explicitly requested. When technical architecture choices are needed after PRD approval, hand off to `prd-to-rfc`.

## 2. Google Stitch Prompt Guardrails

When drafting or refining prompts for Google Stitch:

- **Never mention "uploaded resources", "uploaded SVGs", or "attached source assets".** Refer directly to the existing Stitch project canvas/frames.
- **Suggest attaching running-app screenshots sparingly** — only when aligning with an existing shell layout genuinely requires it.
- **Require clean UI-only frames:** explicitly instruct Stitch never to render specification callouts, dimension arrows, frame IDs, legends, or review notes inside the UI canvas. Keep rationale and dimensions outside frames as separate text.
- **For vector icons or multi-state artwork, require:**
  - one artboard per state with identical `viewBox`, transparent background (`fill="none"`), and pure vector paths (`<path>`, `<circle>`, `<rect>`) with **zero `<text>` nodes**;
  - inline `<svg>` or fenced SVG markup rather than external `lh3.googleusercontent.com` `<img>` URLs.

## 3. Stitch Archive Extraction & Native Asset Validation (`agent-ctl`)

- **Stage external `.zip` archives cleanly:** If the user points to a Stitch `.zip` outside the workspace, extract it into a temporary staging folder (e.g. `.tmp-stitch/`), run `agent-ctl stitch`, copy only approved assets into `docs/designs/<slug>/`, and **remove `.tmp-stitch/` immediately**.
- **Extract all Stitch asset patterns natively (1–3 ms, zero Python required):**
  - Dry-run inventory of `screen.png`, `<name>.svg/screen.png`, `.svg` files, fenced ```` ```svg ```` Markdown blocks, Base64 SVGs in `code.html`, and inline HTML/JS `<svg>` literals (automatically skipping `<!-- placeholder -->` stubs):
    `agent-ctl stitch extract .tmp-stitch`
  - Extract discovered assets to a folder:
    `agent-ctl stitch extract .tmp-stitch --out docs/designs/<slug>/extracted`
  - Validate extracted SVGs (`viewBox` present, well-formed `<svg>`, zero font-dependent `<text>` nodes):
    `agent-ctl stitch validate-svg docs/designs/<slug>/extracted`
- **Offline `code.html` caveat:** Stitch `code.html` exports frequently reference remote `https://lh3.googleusercontent.com/aida/...` URLs that fail offline; always treat local `screen.png` renders in the archive as the visual ground truth.

## 4. Visual Acceptance Gate

Never mark UI work complete from code or unit tests alone:
- Capture an implementation screenshot at matching viewport scale.
- If the repository includes `scripts/New-UiAcceptanceBench.ps1` (`has_ui=true`), generate a standalone interactive Onion-Skin / Split-Curtain / Difference HTML bench:
  `.\scripts\New-UiAcceptanceBench.ps1 -Reference docs/designs/<slug>/approved-reference.png -Candidate <actual.png> -Output <bench.html>`
