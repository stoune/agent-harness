# Opinionated Agent Development Toolkit (`agent-harness`)

> **[Українська документація (README.uk.md)](./README.uk.md)** | **[Technical Reference (docs/reference.md)](./docs/reference.md)** | **[Decision Log (docs/decisions.md)](./docs/decisions.md)**
> **🇺🇦 Support Ukraine's Armed Forces:** [Donate to Come Back Alive](https://savelife.in.ua/en/donate-en/)

[![Stand With Ukraine](https://raw.githubusercontent.com/vshymanskyy/StandWithUkraine/main/banner2-direct.svg)](https://vshymanskyy.github.io/StandWithUkraine/)

## What It Is

`agent-harness` is a portable toolkit whose primary purpose is to support task workflows for people and AI coding agents. It provides planning instructions, task cards, and local coordination for both lightweight and more structured development processes.

Its goal is a **one-person software factory**: a repeatable way for one developer to plan, build, review, and verify software with AI assistance. It aims to reduce routine work and token use while keeping decisions and responsibility with the developer.

The local `agent-ctl` CLI supports that workflow by creating and validating cards, synchronizing roadmap indexes, and managing temporary claims across worktrees. Guardrails, privacy checks, stack-specific checks, and UI tools are supporting capabilities.

It combines three parts:

- **Global chat skills** (`/bootstrap-harness`, `/task`, `/prd-to-rfc`, `/board`) for bootstrapping projects and planning work with the appropriate level of detail;
- **A modular `Copier` template** that generates only the files matching your repository stack and upgrades cleanly later;
- **A fast local CLI (`agent-ctl`)** that supports task planning and coordination, plus Git/agent safety hooks, privacy scans, and UI mockup checks.

---

## Why Use It

- **Choose the task workflow.** In `lite` mode, small fixes need no planning files and features use one short spec card. In `standard` mode, product requirements and technical RFCs are separate, and accepted work is decomposed into implementation slices. With a sharded roadmap, these slices use task cards. ADRs remain a repository-specific decision practice, not an automated approval gate.
- **Coordinate parallel work.** Separate task cards reduce contention over a shared plan; temporary claims record active work across `git worktree` checkouts. They do not eliminate Git conflicts or replace review.
- **Stop copying agent rules by hand across repositories.** Attach a proven setup in one command and pull future improvements via `copier update` without overwriting local project rules.
- **Keep every project clean of foreign tooling.** Kotlin, Rust, TypeScript, and Terraform repositories get only native instructions and linters — never unwanted Python scripts, `pyproject.toml`, or `.venv`.
- **Catch destructive commands before they run.** Local hooks block risky shell actions (`terraform destroy`, broad process kills, unapproved `git push`, staged secrets) in milliseconds with no CI lock-in.

---

## Getting Started

### 1. Install once on your machine

**Windows (PowerShell):**

```powershell
.\scripts\Install-Harness.ps1 -EnsureCopier
```

*(No local Rust or Visual Studio Build Tools? Run `.\scripts\Install-Harness.ps1 -BuildMode Docker -EnsureCopier` to compile the native `agent-ctl.exe` in a one-shot container.)*

**Linux / macOS / WSL:**

```sh
sh ./scripts/install-harness.sh
```

Make sure `~/.cargo/bin` is in your `PATH`.

### 2. Attach the harness to a project

Open any new or existing repository in your IDE or terminal agent and type:

```text
/bootstrap-harness
```

The agent detects your project stack, confirms the options with you, and generates the setup.
*(Prefer the terminal directly? Run `copier copy --trust <path-or-git-url-to-agent-harness> .`)*

Then run the preflight check once to activate local `.githooks`:

```powershell
# Windows
.\scripts\Invoke-FastGates.ps1
```

```sh
# Linux / macOS / WSL
sh ./scripts/fast-gates.sh
```

### 3. Use the simplified daily workflow

| Scenario | How it works |
| --- | --- |
| **Small fix or refactor (`1–2` files)** | Ask in chat as usual — the agent posts a 3-line plan and edits directly with zero `docs/` files |
| **New feature** | Run `/task <idea>` — 2–3 quick questions produce **one** `1-Card Spec` in `docs/tasks/<ID>.md` instead of separate `PRD + RFC` files |
| **See what is in progress** | Run `/board` or ask the agent to show the board. It opens a local read-only page or answers in chat |
| **Learn a technology** | Select `workflow_mode=learn` and tracks such as Git, Docker, C, Python, Rust, or Zig; use `/learn-init`, `/lab`, `/hint`, and `/check` |
| **Technical choice (library / DB / layer rule)** | Append **1 row** to `docs/decisions.md` instead of creating separate ADR files |
| **UI mockup review (Stitch / screenshot)** | Run `/stitch-mockup-to-prd` and inspect pixel alignment in the standalone HTML bench |
| **Run all local checks before commit** | `.\scripts\Invoke-FastGates.ps1` or `sh ./scripts/fast-gates.sh` |
| **Update the harness to a newer version** | `/bootstrap-harness` or `copier update --trust --defaults` |
| **View tasks in Copilot** | Ask the agent to open the **Project Tasks** canvas (ID: `agent-harness-project-tasks`) |

---

### Push your changes manually

Agents do not push unless you tell them to. To publish your work yourself, use your own terminal (PowerShell or a POSIX shell), not the agent chat.

1. Check the branch, uncommitted files, and the commits that are not on the remote yet:

   ```sh
   git status
   git log --oneline HEAD --not --remotes
   ```

2. Scan the project files for private data:

   ```sh
   agent-ctl privacy scan
   ```

3. Push the current branch. `-u` links it to the remote branch, so later a plain `git push` is enough:

   ```sh
   git push -u origin HEAD
   ```

Agent rules and approval prompts do not apply to your terminal, but the Git hook `.githooks/pre-push` does. It allows only `main`, `feature/*`, `bug/*`, and `hotfix/*` branches and blocks branch deletion. To push a tag, set `AGENT_APPROVED_GIT_TAG_PUSH` to its exact ref, such as `refs/tags/v1.2.0`. If your branch has another name, such as `feat/login`, rename it first with `git branch -m feature/login`. If the remote rejects the push because it has newer commits, run `git pull --rebase` and push again; do not use `--force`.

---

### Project Task Canvas

The canvas displays cards from `docs/tasks/`. To change a status, select it on a card and click **Зберегти** (Save); click **Оновити список** (Refresh list) to load external changes. Status updates are written to the Markdown card. If the canvas is not listed, reload extensions or start a new Copilot session.

Completed cards are hidden by default; the show-completed filter is not an archive and does not change files. The **Архівувати** (Archive) button on a completed card moves it to `docs/archive/tasks/`. Archiving requires file system support for hard links. The list loads all active cards and does not poll for external changes. Board saves check the loaded file revision and report conflicts; refresh and retry if a card changed. This check is not a full atomic compare-and-swap against editors that do not use the board lock. The existing canvas action checks the expected status only. The local adapter is not a sandbox, does not manage claims or enforce dependency rules, and does not sync the roadmap; run `agent-ctl plan sync` separately after archiving or changing a status when needed.

This is a native canvas for hosts that support Copilot SDK Extensions. OpenCode does not open it automatically; in OpenCode, view or edit the cards directly in `docs/tasks/`.

With `agent_targets=opencode`, the generated `.opencode/opencode.json` exposes repository skills and instruction files. OpenCode loads configured instruction files in every session; it does not apply their `applyTo` metadata for per-file scoping. It asks before commands such as `git push` and blocks name-based process kills; see the [technical reference](./docs/reference.md) for the rules and their limits. Copier also generates `.agents/skills/`, so OpenCode finds generated skills from subdirectories. Tool-hook parity is not included.

With `agent_targets=codex`, Copier writes `.codex/hooks.json` and exposes generated project skills in `.agents/skills/` from their canonical `.github/skills/` sources. The hook registers startup context and a shell command guardrail for supported Codex shell calls. Codex `PreToolUse` does not support `ask` decisions, so a command that needs approval is denied with guidance; other hosts keep their native approval behavior. Use a matching `agent-ctl` build and review/trust the hooks in Codex before using them.

### Optional: Gemma 4 E2B on an Intel Mac

[Unsloth Studio](https://unsloth.ai/docs/new/studio/install) documents support for Intel Macs running macOS 12 or newer and runs GGUF models through llama.cpp without requiring a GPU. This is separate from Docker Model Runner. OpenCore Legacy Patcher on a specific Late 2013 Mac has not been tested here.

1. Install Unsloth Studio using its [official instructions](https://unsloth.ai/docs/new/studio/install).
2. From this repository's root, run one of these modes:

```sh
# Open Unsloth Studio with Gemma 4 E2B:
sh ./scripts/run-gemma4-e2b-studio.sh

# Launch OpenCode with Gemma 4 E2B:
sh ./scripts/run-gemma4-e2b-opencode.sh
```

The scripts use `unsloth/gemma-4-E2B-it-qat-GGUF:UD-Q4_K_XL`, a 4-bit QAT GGUF suitable for a memory-constrained machine. The OpenCode mode requires the OpenCode CLI; `--disable-tools` turns off Unsloth-side tools so OpenCode can use its own file-editing tools. Set `UNSLOTH_MODEL` to use another model.

CPU inference may be slow, and long context increases memory use. Check available memory and performance on your Mac; these scripts do not verify OCLP compatibility or performance on a specific Late 2013 model. See [Gemma 4 for Unsloth](https://unsloth.ai/docs/models/gemma-4) and [Unsloth with OpenCode](https://unsloth.ai/docs/integrations/opencode) for details.

## Supported Stacks & Agent Clients

- **Capability Packs:** Kotlin (`JVM` & `Android`), Rust, Python, TypeScript / Web, Infrastructure as Code (`Terraform` / `Terragrunt` / `YAML`), and UI workflows (`Google Stitch` + standalone HTML visual diff bench).
- **Learning tracks:** optional beginner curricula for Git, Docker, C, Python, Rust, and Zig, with practical exercises and knowledge checks.
- **Agent Clients:** GitHub Copilot, Claude Code, Codex, Antigravity, and OpenCode.

---

## Reference & Project Decisions

This repository follows its own simplified `lite` workflow without splitting docs into `PRD / RFC / ADR`:

- **[Technical Reference (docs/reference.md)](./docs/reference.md)** — Three-Tier layout, full `copier.yml` flag matrix, per-stack CLI examples, and `agent-ctl` command & hook contracts.
- **[Decision Log (docs/decisions.md)](./docs/decisions.md)** — core architectural decisions and trade-offs in a single table.
- **[Task Roadmap (docs/roadmap.md)](./docs/roadmap.md)** — auto-synced index of `docs/tasks/` cards.

### Contributing & Self-Test

```powershell
# Build agent-ctl with strict Clippy lints and unit/integration tests
.\scripts\Build-AgentCtl.ps1 -Clippy -Test

# Run end-to-end template generation, hook guardrail, and copier update tests
.\scripts\Test-HarnessE2E.ps1          # Windows
# sh ./scripts/test-harness-e2e.sh     # Linux / macOS / WSL
```

## License

[MIT](./LICENSE)

## Support Ukraine 🇺🇦

Ukraine is defending itself against a full-scale invasion. If you can, please
support the Armed Forces of Ukraine by donating to
[Come Back Alive (Повернись живим)](https://savelife.in.ua/en/donate-en/).

Glory to Ukraine! Glory to the Heroes! (Слава Україні! Героям слава!)
