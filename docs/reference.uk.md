# Технічний довідник `agent-harness`

> **[English Reference (reference.md)](./reference.md)** | **[Назад до README](../README.uk.md)** | **[Журнал рішень (decisions.md)](./decisions.md)**

Практичний довідник з улаштування харнесу, усіх прапорців шаблону `copier.yml` та команд утиліти `agent-ctl`. Архітектурні рішення та їхні причини зведені в одну таблицю [`docs/decisions.md`](./decisions.md).

---

## 1. Як влаштована взаємодія компонентів

```mermaid
flowchart LR
    subgraph DevMachine["Машина розробника (~/.agents та ~/.cargo/bin)"]
        Skills["Глобальні скіли\n(/bootstrap-harness, /task, /stitch-mockup-to-prd)"]
        Bin["Нативний CLI\nagent-ctl (1-3 мс)"]
        Tpl["Шаблон Copier\n(copier.yml + template/)"]
    end

    subgraph TargetRepo["Підключений репозиторій"]
        Core["Рівень 1: Core Pack\nAGENTS.md, harness.toml,\nguardrails.json, .githooks/"]
        Packs["Рівень 2: Capability Packs\nKotlin | Rust | Python | TS | IaC | UI"]
        Plan["Спрощений план (lite)\ndocs/tasks/<ID>.md + docs/decisions.md"]
        Claims["$GIT_COMMON_DIR/\nagent-claims.json (поза Git)"]
    end

    Skills -->|copier copy / update| Tpl
    Tpl --> Core
    Tpl --> Packs
    Tpl --> Plan
    Bin -->|preToolUse / sessionStart / .githooks| Core
    Bin -->|new / claim / sync / validate| Plan
    Bin -->|між-worktree lock| Claims
```

| Рівень | Де живе | Що входить |
|---|---|---|
| **Рівень 0 — Профіль користувача** | Глобальні налаштування IDE / агента | Особиста мова спілкування та формат відповідей — **не копіюються** у репозиторії. |
| **Рівень 1 — `Core Pack`** | Кожен підключений проєкт | `AGENTS.md`, `.github/harness.toml`, `.github/hooks/guardrails.json`, `.githooks/{commit-msg,pre-commit,pre-push,post-merge}`, скіл `/task`, таблиця `docs/decisions.md`, план `docs/roadmap.md` + `docs/tasks/<ID>.md` та скрипти швидких перевірок (`Invoke-FastGates.ps1` / `fast-gates.sh`). |
| **Рівень 2 — `Capability Packs`** | Вмикаються прапорцями під стек | Вузькі `.github/instructions/*.instructions.md` (`applyTo`), скіли `verify-*`, тести меж модулів та лінтери конкретного стеку. |

---

## 2. Прапорці шаблону (`copier.yml`)

| Прапорець | Значення (типово) | Автодетект | Що додає у проєкт |
|---|---|---|---|
| `workflow_mode` | `lite` \| `standard` \| `learn` (`lite`) | Типово `lite` (`standard` лише якщо вже є `docs/rfcs/` або `docs/adr/`) | **`lite`:** адаптивне планування фіч через одну картку `/task`. **`learn`:** додає інструкції наставника та скіли навчання; вибрані треки генерують плани курсів у `docs/learning/README.md`. |
| `learn_git`, `learn_docker`, `learn_c`, `learn_python`, `learn_rust`, `learn_zig` | `bool` (`false`, лише у режимі `learn`) | Немає | Додає план вибраного курсу з практичними завданнями та питаннями для перевірки. Це навчальні плани, а не виконувані автогрейдери. |
| `include_starter_examples` | `bool` (`true`) | Увімкнено | Створює зразок картки `docs/tasks/T-001.md`, стартові рядки в `docs/decisions.md` і путівник `docs/QUICKSTART-AGENT.md`. |
| `stack_kotlin` | `none` \| `jvm` \| `android` (`none`) | `settings.gradle.kts`, `build.gradle.kts`, `AndroidManifest.xml` | `kotlin.instructions.md`, `verify-kotlin`, ворота `detekt`, тест шарів **Konsist** (`config/konsist/ArchitectureKonsistTest.kt`) + приклад **Kotest Property**. |
| `kotlin_base_package` | `str` (`com.example.app`) | При `stack_kotlin != 'none'` | Базовий пакет для правил `ArchitectureKonsistTest.kt`. |
| `stack_rust` | `bool` (`false`) | `Cargo.toml` | `rust.instructions.md`, `deny.toml` (`cargo-deny`), `verify-rust`, ворота `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo deny`, `cargo modules`. |
| `stack_python` | `bool` (`false`) | `pyproject.toml` | `python.instructions.md`, `tach.toml` (межі модулів), `verify-python`, ворота `uv run --locked ruff`, `tach` і вибраний засіб перевірки типів. |
| `python_type_checker` | `mypy` \| `ty` \| `both` (`mypy`) | Лише коли `stack_python == true` | Вибирає `python -I -m mypy`, `python -I -m ty check` або обидва засоби в заблокованому Python-середовищі. Python-перевірки працюють за наявності `pyproject.toml`. Залежності, конфігурацію та область перевірки визначає сам проєкт; шаблон не створює `pyproject.toml` чи lock-файл. |
| `python_src_root` | `str` (`src`) | При `stack_python == true` | Коренева директорія коду для `tach.toml`. |
| `stack_iac` | `bool` (`false`) | `*.tf`, `terragrunt.hcl`, `ansible.cfg` | `iac.instructions.md`, `verify-iac`, блокування `destroy` і `apply -auto-approve` у `preToolUse`, ворота `terraform fmt`, `tflint`, `yamllint`, `trivy config`. |
| `stack_ts` | `bool` (`false`) | `package.json`, `tsconfig.json` | `typescript.instructions.md`, `.dependency-cruiser.cjs` (цикли та шари), `verify-ts`, ворота `biome check`, `tsc --noEmit`, `depcruise`. |
| `has_ui` | `bool` (`false`) | Compose, Web UI, Desktop UI | Скіл `stitch-mockup-to-prd`, однофайловий HTML-стенд порівняння верстки (`onion-skin-template.html`) і `New-UiAcceptanceBench.ps1` / `new-ui-acceptance-bench.sh`. |
| `agent_targets` | `str` (`github`) | `github`, `claude`, `codex`, `antigravity`, `opencode` або `all` | Спільний `AGENTS.md`; додає `CLAUDE.md` + `.claude/settings.json` для `claude`, `.agent/rules/harness.md` для `antigravity` і `.opencode/opencode.json`, що підключає project skills та файли інструкцій до `opencode`. |
| `docs_language` | `str` (`en`) | Локалізовані `README.md` / `docs/` | Якщо `!= 'en'` (наприклад, `uk`), вмикає `.github/instructions/documentation.instructions.md` (машинні правила англійською, документація для людей — мовою проєкту). |
| `chat_language` | `str` (`inherit`) | Опційно | Мова відповідей агента в чаті (`inherit`, `uk`, `en` тощо). |
| `use_sharded_roadmap` | `bool` (`true`, обов'язковий у режимі `learn`) | Увімкнено, крім режиму `learn`, де він обов'язковий | Індекс `docs/roadmap.md` (`<= 25 КБ`) + картки `docs/tasks/<ID>.md` + спільні блокування у `$GIT_COMMON_DIR/agent-claims.json`. |
| `protected_branches` | `str` (`main, master`) | Основні гілки | Гілки, захищені у `preToolUse` від прямого перемикання та примусових мутацій. |
| `include_copilot_coauthor` | `bool` (`false`) | Немає | Записує `guardrails.include_copilot_coauthor` у `.github/harness.toml`; коли налаштування вимкнене, hook `commit-msg` видаляє точний trailer Copilot з нових комітів. |

Якщо `agent_targets` містить `opencode`, `.opencode/opencode.json` додає наявні `.github/skills` та `.github/instructions/*.instructions.md` до discovery OpenCode. Шлях до skills обчислюється від активної робочої директорії OpenCode; запускайте його з кореня репозиторію. Налаштовані файли інструкцій завантажуються в кожній сесії; OpenCode не застосовує їхні метадані `applyTo` для вибору за файлами, тому інструкції всіх згенерованих стеків залишаються в контексті. Це не додає сумісності hooks або permissions OpenCode.

### Приклади пакетного виклику `copier` із термінала

```powershell
# Kotlin Android + Compose UI (жодних файлів Python чи Rust)
copier copy --trust --defaults `
  -d project_name=my-android-app `
  -d stack_kotlin=android -d kotlin_base_package=com.example.mobile -d has_ui=true `
  <шлях-або-git-url-до-agent-harness> .

# Rust + Terraform / Terragrunt
copier copy --trust --defaults `
  -d project_name=edge-infra -d stack_rust=true -d stack_iac=true `
  <шлях-або-git-url-до-agent-harness> .

# Python-сервіс (uv + ruff + tach + типовий mypy)
copier copy --trust --defaults `
  -d project_name=billing-service -d stack_python=true -d python_src_root=src `
  <шлях-або-git-url-до-agent-harness> .

# Вибір ty або обох засобів (проєкт має сам оголосити вибрані залежності)
copier copy --trust --defaults `
  -d project_name=billing-service -d stack_python=true -d python_type_checker=ty `
  <шлях-або-git-url-до-agent-harness> .

# TypeScript / Web + UI-стенд
copier copy --trust --defaults `
  -d project_name=web-portal -d stack_ts=true -d has_ui=true `
  <шлях-або-git-url-до-agent-harness> .

# Оновлення підключеного проєкту (та опційне вмикання нового стеку)
copier update --trust --defaults -d stack_iac=true
```

---

## 3. Команди `agent-ctl`

### Задачі та паралельний план (`plan`)

```text
agent-ctl plan new <TITLE> [--id <ID>] [--priority <P0..P3|independent>] [--status <STATUS>] [--depends-on <ID,ID>] [--plan <NAME>] [--summary <TEXT>] [--sync]
agent-ctl plan status [--plan <NAME>] [--ready]
agent-ctl plan claim <TASK_ID> [--status <STATUS>] [--ttl-minutes <MIN>] [--note <TEXT>] [--force]
agent-ctl plan progress <TASK_ID> [--status <STATUS>] [--note <TEXT>] [--check <TEXT>...] [--ttl-minutes <MIN>] [--force]
agent-ctl plan release <TASK_ID> [--force]
agent-ctl plan validate
agent-ctl plan sync [--check] [--from-index]
```

- Картки зберігаються окремо в `docs/tasks/<ID>.md`, тому паралельні агенти в різних `git worktree` не конфліктують.
- Бронювання сесій (`claim` / `progress` / `release`) лежать у `$GIT_COMMON_DIR/agent-claims.json` поза Git-індексом.
- `.githooks/pre-commit` автоматично викликає `plan sync --from-index` та `plan validate`, коли в коміті змінено задачі або індекс.
- `.githooks/pre-push` дозволяє лише `main`, `feature/*` і `bug/*` як локальний source ref і віддалений destination ref. Хук блокує теги, видалення та інші refs, зокрема `refs/agents/*`. Це клієнтська перевірка: її можна обійти через `git push --no-verify` або вимкнення хуків; для невідворотної заборони налаштуйте серверні правила.

### Хуки, приватність та уроки (`hook`, `privacy`, `lesson`)

```text
agent-ctl hook session-start
agent-ctl hook pre-tool-use
agent-ctl hook normalize-lf (--staged | --worktree)
agent-ctl hook commit-msg <MESSAGE_FILE>
agent-ctl privacy scan [--staged] [--approve-git-identities <AUTHOR_AND_COMMITTER>]
agent-ctl lesson list
agent-ctl lesson add --symptom <TEXT> --assumption <TEXT> --check <TEXT> --test <TEXT>
```

| Команда | Що робить |
|---|---|
| `hook session-start` | Подає агенту стислий контекст на старті: поточна гілка, `linked_worktree`, активні `[CLAIMED]` та готові задачі. |
| `hook pre-tool-use` | Читає JSON виклику термінала зі `stdin` (працює `fail-closed` при пошкодженому `harness.toml`). Блокує: іменні вбивства процесів (`Stop-Process -Name`, `taskkill /IM`, `pkill`, `killall`), мутації `git stash`, несанкціоновані `git push`/`fetch` (без `AGENT_ALLOW_GIT_REMOTE=1`), прямі дії над `protected_branches` та патерни з `deny_rules` (зокрема `terraform destroy` і `apply -auto-approve`). |
| `hook normalize-lf` | Атомарно конвертує `CRLF -> LF` у текстових файлах, не чіпаючи бінарники, симлінки та `.bat`/`.cmd` скрипти. |
| `hook commit-msg` | Коли `guardrails.include_copilot_coauthor = false`, видаляє з нового повідомлення коміту лише точний trailer Copilot; при `true` не змінює повідомлення. Інші trailers та наявна історія комітів залишаються без змін. |
| `privacy scan` | Евристично перевіряє відстежувані та неігноровані файли робочого дерева або Git-об’єкти індексу з `--staged` на вибрані шаблони, як-от файли/згадки `.env`, локальні шляхи, приватні IPv4-адреси та staged Git-ідентичності. Це не вичерпний пошук секретів і не заміна перевірки коду. Про помилки сканування повідомляється явно. |
| `lesson list` / `add` | Веде структурований список нетривіальних помилок і регресійних перевірок у `docs/lessons.md`. |

Для відповідного правила `approval_rules` змінна `approval_required_env` (типово: `AGENT_APPROVED_LIVE_OPERATION`) підтверджує дозвіл лише тоді, коли її значення є підрядком команди без урахування регістру та має щонайменше 8 символів. Значення `1` не надає дозвіл. Спочатку запитайте користувача, потім задайте змінній схвалену фразу з команди.

`--staged` перевіряє вміст індексу, а не копії у робочому дереві. Сканер приймає ефективні ідентичності автора й комітера без підтвердження, якщо обидві відповідають локальним для репозиторію `user.name` і `user.email`. Якщо змінна середовища змінює будь-яку ідентичність або відповідної локальної конфігурації немає, сканер повідомляє про знахідку приватності, якщо одноразовий виклик не містить `--approve-git-identities "Author: Точне Ім’я <точна-пошта>; Committer: Точне Ім’я <точна-пошта>"`. Значення має точно збігатися з обома ідентичностями, які використає Git, включно з перевизначеннями `GIT_AUTHOR_*` та `GIT_COMMITTER_*`. Це підтвердження стосується лише ідентичностей і не приховує знахідки у вмісті файлів.

Згенерований pre-commit hook необов’язково читає `AGENT_APPROVED_GIT_IDENTITIES` і передає його одним аргументом. Локальні для репозиторію ідентичності, що збігаються з ефективними, не потребують підтвердження. Для інших ідентичностей задайте точне значення автора й комітера для одного схваленого коміту; якщо змінна відсутня або порожня, hook блокує коміт через знахідку ідентичності. Надавайте змінну лише для одного виклику (наприклад, POSIX: `AGENT_APPROVED_GIT_IDENTITIES='Author: ...; Committer: ...' git commit`). Якщо ви задали або експортували її постійно, одразу після коміту очистьте її (`unset AGENT_APPROVED_GIT_IDENTITIES` у POSIX; `Remove-Item Env:\AGENT_APPROVED_GIT_IDENTITIES` у PowerShell).

### Робота з UI-макетами Google Stitch (`stitch`)

```text
agent-ctl stitch extract <EXTRACTED_DIR> [--out <OUT_DIR>]
agent-ctl stitch validate-svg <SVG_FILE_OR_DIR>
agent-ctl stitch ui-bench --reference <IMG> --candidate <IMG> --out <HTML> [--title <TEXT>]
```

- `stitch extract` витягує з експорту Stitch рендери `screen.png`, окремі `.svg`, SVG-блоки з Markdown і Base64-іконки з `code.html`.
- `stitch validate-svg` перевіряє коректність `<svg>`, наявність `viewBox` і відсутність шрифтозалежних тегів `<text>`.
- `stitch ui-bench` збирає однофайловий HTML-стенд порівняння макета з реалізацією (*Onion Skin / Split Curtain / Difference*).
