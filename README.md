# Набір інструментів для агентної розробки з усталеними підходами (`agent-harness`)

> **[Українська документація (README.uk.md)](./README.uk.md)** | **[Technical Reference (docs/reference.md)](./docs/reference.md)** | **[Decision Log (docs/decisions.md)](./docs/decisions.md)**

## What It Is

`agent-harness` is a portable toolkit that attaches ready-to-use AI coding rules, safety guardrails, task workflows, and stack checks to any software repository in a single command.

It combines three parts:

- **Global chat skills** (`/bootstrap-harness`, `/task`, `/stitch-mockup-to-prd`) for bootstrapping projects and planning work directly in your IDE or CLI agent without document ceremony;
- **A modular `Copier` template** that generates only the files matching your repository stack and upgrades cleanly later;
- **A fast local CLI (`agent-ctl`)** that manages conflict-free task cards, Git/agent safety hooks, secret scans, and UI mockup checks.

---

## Why Use It

- **Stop copying agent rules by hand across repositories.** Attach a proven setup in one command and pull future improvements via `copier update` without overwriting local project rules.
- **Keep every project clean of foreign tooling.** Kotlin, Rust, TypeScript, and Terraform repositories get only native instructions and linters — never unwanted Python scripts, `pyproject.toml`, or `.venv`.
- **Lightweight workflow without `PRD / RFC / ADR` document sprawl.** Small fixes happen right in chat with zero extra files, features fit into **one short task card** (`docs/tasks/<ID>.md`) via `/task`, and technical choices add **one row** to `docs/decisions.md`.
- **Run parallel agents without Git merge conflicts.** Tasks live in separate `docs/tasks/<ID>.md` cards so multiple agent sessions or `git worktree` checkouts never fight over one shared plan file.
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
| **Learn a technology** | Select `workflow_mode=learn` and tracks such as Git, Docker, C, Python, Rust, or Zig; use `/learn-init`, `/lab`, `/hint`, and `/check` |
| **Technical choice (library / DB / layer rule)** | Append **1 row** to `docs/decisions.md` instead of creating separate ADR files |
| **UI mockup review (Stitch / screenshot)** | Run `/stitch-mockup-to-prd` and inspect pixel alignment in the standalone HTML bench |
| **Run all local checks before commit** | `.\scripts\Invoke-FastGates.ps1` or `sh ./scripts/fast-gates.sh` |
| **Update the harness to a newer version** | `/bootstrap-harness` or `copier update --trust --defaults` |
| **View tasks in Copilot** | Ask the agent to open the **Project Tasks** canvas (ID: `agent-harness-project-tasks`) |

---

### Project Task Canvas

The canvas displays cards from `docs/tasks/`. To change a status, select it on a card and click **Зберегти** (Save); click **Оновити список** (Refresh list) to load external changes. Status updates are written to the Markdown card. If the canvas is not listed, reload extensions or start a new Copilot session.

This is a native canvas for hosts that support Copilot SDK Extensions. OpenCode does not open it automatically; in OpenCode, view or edit the cards directly in `docs/tasks/`.

With `agent_targets=opencode`, the generated `.opencode/opencode.json` exposes repository skills and instruction files. OpenCode loads configured instruction files in every session; it does not apply their `applyTo` metadata for per-file scoping. Start OpenCode at the repository root; tool-hook parity is not included.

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
