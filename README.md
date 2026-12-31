# agent-harness

**Plan, run and check the work of AI coding agents in your own Git repository.**

> **[Українською](./README.uk.md)** | **[Technical reference](./docs/reference.md)** | **[Decision log](./docs/decisions.md)** | **[Roadmap](./docs/roadmap.md)**
> **🇺🇦 Support Ukraine's Armed Forces:** [Donate to Come Back Alive](https://savelife.in.ua/en/donate-en/)

[![Stand With Ukraine](https://raw.githubusercontent.com/vshymanskyy/StandWithUkraine/main/banner2-direct.svg)](https://vshymanskyy.github.io/StandWithUkraine/)

`agent-harness` is a set of tools for a developer who works with AI agents such as GitHub Copilot, Claude Code, Codex, Antigravity or OpenCode. It gives every project the same way to describe a task, the same safety rules, and one board that shows what is going on. Everything is stored in files and Git on your computer. There is no server and no account.

The goal is a **one-person software factory**: agents do the routine work, and you keep the decisions.

![The board of a demo project: two tasks need the user, two are in progress, two are next](./docs/assets/board.png)

## What's new in 2.0 (alpha)

The current version is `2.0.0-alpha.4`. [Download it](https://github.com/stoune/agent-harness/releases/tag/agent-ctl/v2.0.0-alpha.4) or [install it from source](#getting-started). It is an early test version of the 2.x line. There was no 1.x.

- **A board for all your agents.** Run `agent-ctl board serve` to open a local page with three main columns: *Needs you*, *In progress* and *Next*. It collects task cards from every Git worktree of the clone and refreshes itself. If an agent gave its name, the board shows who holds the task. The page is read-only and works offline.
- **The `/board` skill.** Ask your agent to "show the board" in any project with task cards. The agent opens the page or answers in chat.
- **Board data for scripts.** `agent-ctl board snapshot --json` prints the same data as JSON.
- **One broken file no longer hides the rest.** The board names the damaged card or claim and still shows the others.
- **Your choice about co-author lines.** The template can now remove the default co-author lines of Claude Code, Codex, Cursor and Aider from commits, not only the Copilot line.
- **First parts of a configurable workflow.** You can describe task states and transitions in a TOML file and check it with `agent-ctl workflow validate`. The task commands do not enforce it yet.

**Do I need to migrate?** No. The board reads the task cards you already have. Update `agent-ctl` and the skills by running the installer again.

**Not ready yet:** changing tasks from the board and migrating cards to a custom workflow. In the Codex sandbox on Linux and WSL, the board needs your permission to open a local port.

## When it helps

| Your situation | What you get |
| --- | --- |
| Several agents work at the same time and you lose track | One board shows what is in progress, where, and what waits for you |
| Two agents may take the same task | An agent claims a task first, and other worktrees of the clone see the claim |
| An agent starts coding before the task is clear | `/task` asks 2–3 questions and writes one short task card |
| You copy `AGENTS.md` and hooks from project to project | One template creates them, and `copier update` brings later improvements |
| You worry that an agent will run `git push` or `terraform destroy` | Local hooks block risky commands or ask you first |

It is probably **not for you** if you want a hosted team tracker, or if you use an agent only for occasional small questions.

## How it works

### From an idea to a finished task

```mermaid
flowchart TB
    Idea["You describe<br/>an idea"] --> Size{"How big<br/>is it?"}
    Size -->|"1–2 files"| Plan["Short plan<br/>in chat"]
    Size -->|"a feature"| Card["Task card<br/>in docs/tasks"]
    Card --> Claim["Agent claims<br/>the task"]
    Plan --> Work["Agent writes code<br/>and runs checks"]
    Claim --> Work
    Work --> Accept{"You review<br/>the result"}
    Accept -->|"needs changes"| Work
    Accept -->|"accepted"| Done["Done"]
```

A **task card** is a Markdown file with a goal, limits and acceptance checks. This is the `lite` mode. For bigger work, the `standard` mode adds product requirements (PRD) and a technical design (RFC) before the cards.

### Several agents, one board

```mermaid
flowchart TB
    subgraph Clone["One Git clone on your computer"]
        subgraph Agents["Agents in separate worktrees"]
            direction TB
            A["Worktree 1<br/>Claude Code"]
            B["Worktree 2<br/>Codex"]
            C["Worktree 3<br/>Copilot"]
        end
        Cards[("Task cards<br/>Markdown files")]
        Claims[("Claims<br/>Git refs")]
        Agents -->|"describe work"| Cards
        Agents -->|"I am working on this"| Claims
    end
    Cards --> Board["agent-ctl board"]
    Claims --> Board
    Board --> You["You see what needs you,<br/>what is in progress,<br/>what is next"]
```

A **worktree** is an extra working folder of the same repository, so each agent can edit files without touching the others. A **claim** is a temporary note "I am working on this task". It expires if nobody renews it. Claims do not lock files and do not prevent merge conflicts. Separate clones do not see each other's claims.

### What is inside

```mermaid
flowchart LR
    subgraph Harness["agent-harness"]
        Skills["Chat skills<br/>/task, /board, ..."]
        Template["Project template<br/>Copier"]
        CLI["agent-ctl<br/>native command-line tool"]
    end
    Skills -->|"teach"| Agent["Your AI agent"]
    Template -->|"creates rules, hooks<br/>and checks"| Project["Your project"]
    CLI -->|"cards, claims, board,<br/>guardrails, privacy scan"| Project
    Agent -->|"works in"| Project
```

- **Chat skills** are instructions that agents load when needed: `/bootstrap-harness`, `/task`, `/prd-to-rfc`, `/stitch-mockup-to-prd`, `/board` and `/qwen-svg`.
- **The template** adds only the files for your stack. A Rust or Kotlin project gets no Python scripts or `.venv`.
- **`agent-ctl`** is one native program written in Rust. It manages cards and claims, runs the hooks and serves the board.

The hooks reduce the risk of mistakes. They are not a sandbox and do not replace your review. Support differs between agents; see [client compatibility](./docs/client-compatibility.md).

---

## Getting Started

### 1. Install once on your machine

```sh
git clone https://github.com/stoune/agent-harness.git
cd agent-harness
```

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

**Do not want to build `agent-ctl`?** Download a ready-made program from [GitHub Releases](https://github.com/stoune/agent-harness/releases), so you need neither Rust nor Docker:

| Your computer | File name ends with |
| --- | --- |
| Windows | `x86_64-pc-windows-msvc.zip` |
| Linux or WSL, Intel or AMD processor | `x86_64-unknown-linux-musl.tar.gz` |
| Linux, ARM processor | `aarch64-unknown-linux-musl.tar.gz` |
| Mac, Apple processor | `aarch64-apple-darwin.tar.gz` |
| Mac, Intel processor | `x86_64-apple-darwin.tar.gz` |

1. Unpack the archive and put `agent-ctl` (`agent-ctl.exe` on Windows) into a folder from your `PATH`.
2. The archive holds only the program. To install the skills, run the installer from the cloned repository without the build:

```powershell
# Windows
.\scripts\Install-Harness.ps1 -SkipAgentCtlBuild -EnsureCopier
```

```sh
# Linux / macOS / WSL
SKIP_AGENT_CTL_BUILD=1 sh ./scripts/install-harness.sh
```

The programs are not code-signed, so Windows or macOS may show a warning. Compare the download with `SHA256SUMS` from the same release.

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
| **Draw an icon, diagram or book illustration** | Run `/qwen-svg` and describe the picture. The agent writes an editable SVG. The text of the skill also works as a prompt for a local model |
| **Run all local checks before commit** | `.\scripts\Invoke-FastGates.ps1` or `sh ./scripts/fast-gates.sh` |
| **Update the harness to a newer version** | `/bootstrap-harness` or `copier update --trust --defaults` |
| **View tasks in Copilot** | Ask the agent to open the **Project Tasks** canvas (ID: `agent-harness-project-tasks`) |

---

<details>
<summary><b>Push your changes manually</b></summary>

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

</details>

<details>
<summary><b>Task canvas in Copilot, and notes for OpenCode and Codex</b></summary>

The canvas displays cards from `docs/tasks/`. To change a status, select it on a card and click **Зберегти** (Save); click **Оновити список** (Refresh list) to load external changes. Status updates are written to the Markdown card. If the canvas is not listed, reload extensions or start a new Copilot session.

Completed cards are hidden by default; the show-completed filter is not an archive and does not change files. The **Архівувати** (Archive) button on a completed card moves it to `docs/archive/tasks/`. Archiving requires file system support for hard links. The list loads all active cards and does not poll for external changes. Board saves check the loaded file revision and report conflicts; refresh and retry if a card changed. This check is not a full atomic compare-and-swap against editors that do not use the board lock. The existing canvas action checks the expected status only. The local adapter is not a sandbox, does not manage claims or enforce dependency rules, and does not sync the roadmap; run `agent-ctl plan sync` separately after archiving or changing a status when needed.

This is a native canvas for hosts that support Copilot SDK Extensions. OpenCode does not open it automatically; in OpenCode, view or edit the cards directly in `docs/tasks/`.

With `agent_targets=opencode`, the generated `.opencode/opencode.json` exposes repository skills and instruction files. OpenCode loads configured instruction files in every session; it does not apply their `applyTo` metadata for per-file scoping. It asks before commands such as `git push` and blocks name-based process kills; see the [technical reference](./docs/reference.md) for the rules and their limits. Copier also generates `.agents/skills/`, so OpenCode finds generated skills from subdirectories. Tool-hook parity is not included.

With `agent_targets=codex`, Copier writes `.codex/hooks.json` and exposes generated project skills in `.agents/skills/` from their canonical `.github/skills/` sources. The hook registers startup context and a shell command guardrail for supported Codex shell calls. Codex `PreToolUse` does not support `ask` decisions, so a command that needs approval is denied with guidance; other hosts keep their native approval behavior. Use a matching `agent-ctl` build and review/trust the hooks in Codex before using them.

</details>

<details>
<summary><b>Optional: Gemma 4 E2B on an Intel Mac</b></summary>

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

</details>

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
