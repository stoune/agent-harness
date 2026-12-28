---
name: bootstrap-harness
description: Detect project technology stack markers and initialize or update the modular Agentic Development Harness via Copier and native agent-ctl.
metadata:
  version: "2.0.0-alpha.1"
---

# Skill: Bootstrap Harness (`/bootstrap-harness`)

## Purpose

Attach or update the modular **Agentic Development Harness** in the current workspace without polluting non-Python or single-stack repositories with unrelated scripts or linters.

## 1. Detect Repository Stack Markers

Inspect root and top-level build manifests in the current workspace before running Copier:

| Workspace Marker | Inferred Copier Flag |
| --- | --- |
| `settings.gradle.kts` or `build.gradle.kts` + (`AndroidManifest.xml` or `com.android`) | `stack_kotlin=android` |
| `settings.gradle.kts` or `build.gradle.kts` (without Android markers) | `stack_kotlin=jvm` |
| Neither Gradle Kotlin marker present | `stack_kotlin=none` |
| `Cargo.toml` | `stack_rust=true` |
| `pyproject.toml` | `stack_python=true` |
| `*.tf`, `terragrunt.hcl`, or `ansible.cfg` | `stack_iac=true` |
| `package.json` or `tsconfig.json` | `stack_ts=true` |
| Jetpack Compose, Web UI (`src/components`, `vite.config.*`, `next.config.*`), or Desktop UI | `has_ui=true` |
| Existing `docs/rfcs/` or `docs/adr/` directories | `workflow_mode=standard` (otherwise default `workflow_mode=lite`) |
| Existing `README.md` or `docs/` written in Ukrainian / non-English prose | `docs_language=uk` (or detected ISO code; default `en`), optional `chat_language=uk` (default `inherit`) |

If `stack_kotlin != none`, also infer `kotlin_base_package` from `namespace = "..."` in `build.gradle.kts` or existing `src/main/kotlin/...` directories.

## 2. Verify Native Prerequisites

1. Run `agent-ctl --version`.
2. If `agent-ctl` is missing from `PATH`, build and install the standalone native binary from `<HARNESS_SRC>`:
   - Windows: `& "<HARNESS_SRC>\scripts\Build-AgentCtl.ps1" -Install` (uses local `cargo` or a one-shot Docker build if Rust is not installed).
   - Linux / macOS: `"<HARNESS_SRC>/scripts/build-agent-ctl.sh"`
3. Run `copier --version`.
4. If `copier` is missing from `PATH`:
   - If `uv` is available, run `uv tool install copier` (or invoke `<HARNESS_SRC>/scripts/Invoke-Copier.ps1` / `<HARNESS_SRC>/scripts/invoke-copier.sh`, which automatically falls back to a one-shot `ghcr.io/astral-sh/uv:python3.12-bookworm-slim` Docker container when neither `copier` nor `uv` is installed on the host).

## 3. Resolve Template Source (`<HARNESS_SRC>`)

When initializing a repository that does not yet have `.copier-answers.yml`, resolve `<HARNESS_SRC>` in this order:

1. Environment variable `AGENT_HARNESS_TEMPLATE` (if non-empty).
2. First line of `~/.agents/harness-source.txt` (written by `Install-Harness.ps1` / `install-harness.sh`).
3. Ask the user for the local path or Git URL of `agent-harness`.

## 4. Confirm Choices and Run Copier

1. Unless the user already specified exact flags in their prompt, confirm the detected flags (`workflow_mode`, `include_starter_examples`, `stack_kotlin`, `stack_rust`, `stack_python`, `stack_iac`, `stack_ts`, `has_ui`, `docs_language`, `chat_language`, `use_sharded_roadmap`, `agent_targets`) with one structured confirmation prompt. Default `workflow_mode` to `lite`, `include_starter_examples` to `true`, and `agent_targets` to `github`; accept comma-separated targets (`github`, `claude`, `codex`, `antigravity`, `opencode`) or `all`.
2. **If `.copier-answers.yml` already exists in the workspace root (`Update` mode):**
   - Verify `git status --porcelain` is clean (`copier update` requires a clean working tree for 3-way merge). If dirty, stop and ask the user before proceeding.
   - Run `copier update --trust --defaults` (append `-d <flag>=<value>` for any newly enabled capability pack).
3. **If `.copier-answers.yml` does not exist (`Copy` mode):**
   - Run one clear `copier copy` command with explicit data flags:

     ```text
     copier copy --trust --defaults \
       -d project_name="<name>" \
       -d project_summary="<one-line summary>" \
       -d workflow_mode="<lite|standard>" \
       -d include_starter_examples=<true|false> \
       -d chat_language="<inherit|en|uk|...>" \
       -d docs_language="<en|uk|...>" \
       -d use_sharded_roadmap=true \
       -d stack_kotlin="<none|jvm|android>" \
       -d stack_rust=<true|false> \
       -d stack_python=<true|false> \
       -d stack_iac=<true|false> \
       -d stack_ts=<true|false> \
       -d has_ui=<true|false> \
       -d agent_targets="github,claude" \
       "<HARNESS_SRC>" .
     ```

     *(Use a comma-separated list from `github`, `claude`, `codex`, `antigravity`, and `opencode`, or use `all`. If `stack_kotlin != none`, include `-d kotlin_base_package="<pkg>"`.)*

## 5. Post-Bootstrap Verification & Starter Showcase

1. If the workspace is a Git repository, run the fast preflight script to set `core.hooksPath = .githooks`, normalize `LF`, and validate the roadmap:
   - Windows: `.\scripts\Invoke-FastGates.ps1`
   - Linux / macOS: `sh ./scripts/fast-gates.sh`
2. Report generated capability packs, active `.github/instructions/*.instructions.md`, and verification status.
3. If `include_starter_examples=true` on a fresh `Copy`, highlight the generated stack-tailored starter examples with clickable links so the user sees how the workflow looks in practice:
   - Sample `1-Card Spec`: `docs/tasks/T-001.md`
   - Lightweight Decision Log (when `workflow_mode=lite`): `docs/decisions.md`
   - Copy-pasteable starter prompts for their stack: `docs/QUICKSTART-AGENT.md`
4. Do not create a Git commit unless the user explicitly asks.
