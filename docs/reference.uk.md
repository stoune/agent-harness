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
        Claims["refs/agent-ctl/claims/v1/<hex-task-id>\nGit common dir"]
    end

    Skills -->|copier copy / update| Tpl
    Tpl --> Core
    Tpl --> Packs
    Tpl --> Plan
    Bin -->|preToolUse / sessionStart / .githooks| Core
    Bin -->|new / claim / sync / validate| Plan
    Bin -->|expected-old CAS| Claims
```

| Рівень | Де живе | Що входить |
|---|---|---|
| **Рівень 0 — Профіль користувача** | Глобальні налаштування IDE / агента | Особиста мова спілкування та формат відповідей — **не копіюються** у репозиторії. |
| **Рівень 1 — `Core Pack`** | Кожен підключений проєкт | `AGENTS.md`, `.github/harness.toml`, `.github/hooks/guardrails.json`, `.githooks/{commit-msg,pre-commit,pre-push,post-merge}`, скіли планування, опційний журнал рішень `lite`, план `docs/roadmap.md` + `docs/tasks/<ID>.md` та скрипти швидких перевірок (`Invoke-FastGates.ps1` / `fast-gates.sh`). |
| **Рівень 2 — `Capability Packs`** | Вмикаються прапорцями під стек | Вузькі `.github/instructions/*.instructions.md` (`applyTo`), скіли `verify-*`, тести меж модулів та лінтери конкретного стеку. |

---

## 2. Прапорці шаблону (`copier.yml`)

| Прапорець | Значення (типово) | Автодетект | Що додає у проєкт |
|---|---|---|---|
| `workflow_mode` | `lite` \| `standard` \| `learn` (`lite`) | Типово `lite` (`standard` лише якщо вже є `docs/rfcs/` або `docs/adr/`) | **`lite`:** адаптивне планування фіч через одну картку `/task`. **`learn`:** додає інструкції наставника та скіли навчання; вибрані треки генерують плани курсів у `docs/learning/README.md`. |
| `include_decision_log` | `bool` (`true`, лише для `lite`) | Увімкнено | Створює журнал рішень `lite` і лічильник ID; `false` вимикає обидва файли. |
| `learn_git`, `learn_docker`, `learn_c`, `learn_python`, `learn_rust`, `learn_zig` | `bool` (`false`, лише у режимі `learn`) | Немає | Додає план вибраного курсу з практичними завданнями та питаннями для перевірки. Це навчальні плани, а не виконувані автогрейдери. |
| `include_starter_examples` | `bool` (`true`) | Увімкнено | Створює зразок картки `docs/tasks/T-001.md`, стартові рядки в `docs/decisions.md` і путівник `docs/QUICKSTART-AGENT.md`. |
| `stack_kotlin` | `none` \| `jvm` \| `android` (`none`) | `settings.gradle.kts`, `build.gradle.kts`, `AndroidManifest.xml` | `kotlin.instructions.md`, `verify-kotlin`, ворота `detekt`, тест шарів **Konsist** (`config/konsist/ArchitectureKonsistTest.kt`) + приклад **Kotest Property**. |
| `kotlin_base_package` | `str` (`com.example.app`) | При `stack_kotlin != 'none'` | Базовий пакет для правил `ArchitectureKonsistTest.kt`. |
| `stack_rust` | `bool` (`false`) | `Cargo.toml` | `rust.instructions.md`, `deny.toml` (`cargo-deny`), `verify-rust`, ворота `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo deny`, `cargo modules`. |
| `stack_python` | `bool` (`false`) | `pyproject.toml` | `python.instructions.md`, `tach.toml` (межі модулів), `verify-python`, ворота `uv run --locked ruff`, `uv run --locked tach` і вибраний засіб перевірки типів. |
| `python_type_checker` | `mypy` \| `ty` \| `both` (`mypy`) | Лише коли `stack_python == true` | Вибирає `python -I -m mypy`, `python -I -m ty check` або обидва засоби в заблокованому Python-середовищі. Python-перевірки працюють за наявності `pyproject.toml`. Залежності, конфігурацію та область перевірки визначає сам проєкт; шаблон не створює `pyproject.toml` чи lock-файл. |
| `python_src_root` | `str` (`src`) | При `stack_python == true` | Коренева директорія коду для `tach.toml`. |
| `stack_iac` | `bool` (`false`) | `*.tf`, `terragrunt.hcl`, `ansible.cfg` | `iac.instructions.md`, `verify-iac`, блокування `destroy` і `apply -auto-approve` у `preToolUse`, ворота `terraform fmt`, `tflint`, `yamllint`, `trivy config`. |
| `stack_ts` | `bool` (`false`) | `package.json`, `tsconfig.json` | `typescript.instructions.md`, `.dependency-cruiser.cjs` (цикли та шари), `verify-ts`, ворота `biome check`, `tsc --noEmit`, `depcruise`. |
| `has_ui` | `bool` (`false`) | Compose, Web UI, Desktop UI | Скіл `stitch-mockup-to-prd`, однофайловий HTML-стенд порівняння верстки (`onion-skin-template.html`) і `New-UiAcceptanceBench.ps1` / `new-ui-acceptance-bench.sh`. |
| `agent_targets` | `str` (`github`) | `github`, `claude`, `codex`, `antigravity`, `opencode` або `all` | Спільний `AGENTS.md`; додає `CLAUDE.md`, `.claude/settings.json` і `.claude/skills/` для `claude`, `.agent/rules/harness.md` для `antigravity`, `.opencode/opencode.json` для skills, інструкцій і дозволів команд OpenCode, `.codex/hooks.json` і `.codex/rules/agent-ctl.rules` для хуків Codex і дозволів на заявки та `.agents/skills/` для project skills у Codex і OpenCode. |
| `docs_language` | `str` (`en`) | Локалізовані `README.md` / `docs/` | Для всіх мов створює `.github/instructions/documentation.instructions.md`. Правила — англійською, документація для людей — мовою `docs_language`. |
| `chat_language` | `str` (`inherit`) | Опційно | Мова відповідей агента в чаті (`inherit`, `uk`, `en` тощо). |
| `use_sharded_roadmap` | `bool` (`true`, обов'язковий у режимі `learn`) | Увімкнено, крім режиму `learn`, де він обов'язковий | Індекс `docs/roadmap.md` (`<= 25 КБ`) + картки `docs/tasks/<ID>.md` + спільні Git-ref claims у `refs/agent-ctl/claims/`. |
| `protected_branches` | `str` (`main, master`) | Основні гілки | Гілки, захищені у `preToolUse` від примусового перемикання, перестворення й видалення. Звичайне перемикання дозволене. |
| `include_copilot_coauthor` | `bool` (`false`) | Немає | Записує `guardrails.include_copilot_coauthor` у `.github/harness.toml`; коли налаштування вимкнене, hook `commit-msg` видаляє точні trailers Copilot (Copilot CLI та coding agent, VS Code) з нових комітів. |
| `include_agent_coauthors` | `bool` (`false`) | Немає | Записує `guardrails.include_agent_coauthors` у `.github/harness.toml`; коли налаштування вимкнене, hook `commit-msg` видаляє trailers співавторства Claude Code, Codex, Cursor та Aider з нових комітів. Якщо в наявному `harness.toml` цього ключа немає, ці trailers залишаються. |

Перевірені середовища, обмеження та перевірки приймання описано в [сумісності клієнтів у Windows](./client-compatibility.uk.md).

### Опційні процесний і картковий графи

Репозиторій може вибрати процесний граф, lifecycle карток, обидва графи або жодного. Налаштуйте кожен вибір окремо в `.github/harness.toml`:

```toml
[workflow]
process_definition = "docs/workflows/lite.toml"

[card_workflow]
definition = "docs/workflows/cards-v1.toml"
```

Процесний граф використовує `.github/workflow.lock` зі схемою `1`. Lifecycle карток використовує `.github/card-workflow.lock` зі схемою `2`. Кожен lock містить `lock_version = 1`, `schema_version`, `workflow_id`, `revision` і SHA-256 точних байтів визначення. Для вибраного графа обов'язковий відповідний lock. Часткова пара є помилкою; невибраний граф лишається опційним. Кожен resolver перевіряє лише поля власної секції вибору, тому помилка в сусідній секції не блокує інший граф. Синтаксична помилка TOML лишається помилкою всього файла. Для карткового графа не потрібна конфігурація процесного. Файли lock створюються або оновлюються лише явною міграцією workflow; не редагуйте їх вручну.

Поточний CLI ще не надає команд для вибору чи міграції workflow репозиторію. Цей контракт конфігурації читає бібліотека workflow; його використовуватимуть наступні зрізи CLI.

Якщо `agent_targets` містить `opencode`, `.opencode/opencode.json` додає наявні `.github/skills` та `.github/instructions/*.instructions.md` до discovery OpenCode. Шлях до skills обчислюється від активної робочої директорії OpenCode, тому Copier також генерує `.agents/skills/`: їх OpenCode знаходить і з підкаталогів. Skills, які ви додали лише в `.github/skills/`, доступні тільки після запуску з кореня репозиторію. Налаштовані файли інструкцій завантажуються в кожній сесії; OpenCode не застосовує їхні метадані `applyTo` для вибору за файлами, тому інструкції всіх згенерованих стеків залишаються в контексті.

Той самий файл додає правила дозволів OpenCode для команд оболонки:

| Дія | Команди |
|---|---|
| `ask` (запит) | `git push`, `git fetch`, `git reset --hard`, `gh pr create`, `gh release create`, `copier update` |
| `deny` (заборона) | `taskkill /IM`, `Stop-Process -Name`, `pkill`, `killall`; зі `stack_iac` також `terraform destroy` і `tofu destroy` |

Правила порівнюють текст команди й не є пісочницею: інші форми команд можуть їх обійти, а деякі безпечні команди можуть викликати запит. `opencode --auto` сам схвалює правила `ask`, але не `deny`. OpenCode не читає власні правила з `.github/harness.toml` і не запускає хуки `agent-ctl`. Правила мають формат `permission` для OpenCode 1 і перевірені на версії 1.19.5.

Якщо `agent_targets` містить `codex`, `.codex/hooks.json` реєструє hooks `SessionStart` та `PreToolUse` для стартового контексту й підтримуваних команд оболонки. Скіли в `.agents/skills/` безпосередньо включають канонічні шаблони з `.github/skills/`, тому кожен скіл має одне джерело. Codex не підтримує інтерактивне рішення hook `ask`. Коли правило вимагає погодження, hook блокує команду й показує пояснення; інші клієнти зберігають власну поведінку запиту дозволу.

`.codex/rules/agent-ctl.rules` дозволяє Codex виконувати `agent-ctl plan claim`, `release` і `progress` поза пісочницею без запиту: заявки зберігаються як Git refs, а пісочниця тримає `.git` доступним лише для читання. Він також дозволяє `agent-ctl board serve`, бо пісочниця на Linux і WSL блокує локальні порти. Коміти, push та інші команди й далі підпорядковані вашим налаштуванням дозволів Codex. Codex читає цей файл лише після того, як ви довірите проєкту, а формат правил експериментальний. Якщо `.git` доступний лише для читання, `plan claim`, `progress` і `release` називають саме цю причину, а не одночасну зміну.

Якщо `agent_targets` містить `claude`, `.claude/settings.json` реєструє hooks `SessionStart` та `PreToolUse`, а Copier генерує `.claude/skills/` з тих самих шаблонів `.github/skills/`.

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

### Короткий індекс для агентів

Ця таблиця допомагає швидко знайти групу команд. Назви команд, прапорці та вивід лише англійською. Деталі кожної групи наведено нижче.

| Група | Призначення | Основні команди | Деталі |
|---|---|---|---|
| `plan` | Картки задач, готові задачі, бронювання | `new`, `status`, `claim`, `progress`, `release`, `validate`, `sync` | [plan](#agent-ctl-plan-examples) |
| `board` | Знімок і локальна сторінка всіх карток і бронювань | `snapshot --json`, `serve` | [board](#agent-ctl-board-examples) |
| `decision` | Журнал рішень | `validate`, `add`, `migrate plan`, `migrate preview`, `migrate apply` | [decision](#журнал-рішень-decision) |
| `hook`, `privacy`, `lesson` | Запобіжники, перевірка приватності, уроки | `privacy scan --staged`, `lesson add` | [hook, privacy та lesson](#agent-ctl-hook-privacy-lesson-examples) |
| `stitch` | Утиліти для макетів Stitch і UI | див. групу | [stitch](#agent-ctl-stitch-examples) |

### Навігаційна довідка

Коренева команда `agent-ctl --help` показує доступні групи команд: `plan`, `board`, `decision`, `hook`, `privacy`, `lesson` і `stitch`. Використовуйте `-h` або `--help` у кореневій команді, після групи або після підкоманди, щоб переглянути відповідну довідку.

```text
agent-ctl --help
agent-ctl plan --help
agent-ctl plan status --help
```

Довідка завершується з кодом `0`, не залежить від Git-репозиторію чи конфігурації та не має побічних ефектів. Приклади команд див. у розділах [plan](#agent-ctl-plan-examples), [hook, privacy та lesson](#agent-ctl-hook-privacy-lesson-examples) і [stitch](#agent-ctl-stitch-examples) нижче.

<a id="agent-ctl-plan-examples"></a>
### Задачі та паралельний план (`plan`)

```text
agent-ctl plan new <TITLE> [--id <ID>] [--priority <P0..P3|independent>] [--status <STATUS>] [--depends-on <ID,ID>] [--plan <NAME>] [--summary <TEXT>] [--sync]
agent-ctl plan status [--plan <NAME>] [--ready]
agent-ctl plan claim <TASK_ID> [--agent <NAME>] [--status <STATUS>] [--ttl-minutes <MIN>] [--note <TEXT>] [--force]
agent-ctl plan progress <TASK_ID> [--agent <NAME>] [--status <STATUS>] [--note <TEXT>] [--check <TEXT>...] [--ttl-minutes <MIN>] [--force]
agent-ctl plan release <TASK_ID> [--force]
agent-ctl plan validate
agent-ctl plan sync [--check] [--from-index]
```

- Картки зберігаються окремо в `docs/tasks/<ID>.md`, що зменшує кількість конфліктів між паралельними агентами.
- `plan new` також перевіряє картки в `docs/archive/tasks/`: їхні ID не можна використати повторно. Якщо архівну картку неможливо прочитати або вона некоректна, команда повідомляє про помилку.
- Створення картки потребує підтримки жорстких посилань у файловій системі. Захист від перезапису не гарантує унікальності ID при одночасному створенні в різних планах або worktree.
- `claim` позначає задачу зайнятою, `progress` записує перебіг, а `release` звільняє бронювання. Це не змінює постійний статус у картці й не блокує редагування файлів.
- `--agent` записує, який агент працює, наприклад `claude-code` або `codex`. Без нього `agent-ctl` бере змінну середовища `AGENT_CTL_AGENT`. Якщо немає й її, ім'я буде `unknown`: програма його не вгадує. `progress` у тому самому worktree зберігає записане ім'я.
- Нові й оновлені бронювання мають версію схеми 2, навіть без імені агента. Старіший `agent-ctl` відхиляє їх із помилкою, і тоді його команди бронювання не працюють у всьому клоні. Оновіть кожен `agent-ctl`, який працює з цим клоном.
- Бронювання має строк дії та координується між пов'язаними worktree одного клону. Після спливу його можна створити знову; `progress` сам його не відновить.
- При конфлікті перевірте `status` і власника. Не використовуйте `--force` автоматично: він обходить перевірку власника, а не захищає файли.
- Якщо CLI повідомляє про пошкоджене чи старе сховище бронювань, не видаляйте файли або refs навмання. Див. [діагностику й відновлення](./claims-git-refs.uk.md#діагностика-і-відновлення).
- `.githooks/pre-commit` автоматично викликає `plan sync --from-index` та `plan validate`, коли в коміті змінено задачі або індекс.
- `.githooks/pre-push` дозволяє гілки `main`, `feature/*`, `bug/*` і `hotfix/*`. Тег дозволено лише тоді, коли `AGENT_APPROVED_GIT_TAG_PUSH` точно збігається з його повним ref (наприклад, `refs/tags/v0.6.0`); задавайте змінну лише після дозволу користувача на цей push. Видалення та refs на кшталт `refs/agents/*` лишаються заблокованими. Це клієнтська перевірка: її можна обійти через `git push --no-verify` або вимкнення хуків; для невідворотної заборони налаштуйте серверні правила.

#### Реалізація бронювань

Почніть із простого пояснення в [описі бронювань](./claims-git-refs.uk.md). Далі в ньому є окремі рівні про дані та внутрішню реалізацію з діаграмами.

### Визначення процесів (`workflow`)

`agent-ctl workflow validate <FILE>` перевіряє визначення у форматі TOML.
`agent-ctl workflow show <FILE>` показує його стани, переходи та кроки.
`agent-ctl workflow start <DEFINITION> <INSTANCE>` створює екземпляр у
початковому стані; `status` показує його стан, а
`transition <DEFINITION> <INSTANCE> <TO>` переходить лише дозволеним ребром.

Див. [опис процесів](./workflows/README.uk.md) і приклади:
[lite](./workflows/lite.toml) та [standard](./workflows/standard.toml).
Це приклади процесів, але не статуси карток. Із кореня репозиторію перевірте
й перегляньте обидва:

```powershell
.\scripts\Build-AgentCtl.ps1 -Mode Native
.\agent-ctl\target\release\agent-ctl.exe workflow validate .\docs\workflows\lite.toml
.\agent-ctl\target\release\agent-ctl.exe workflow show .\docs\workflows\lite.toml
.\agent-ctl\target\release\agent-ctl.exe workflow validate .\docs\workflows\standard.toml
.\agent-ctl\target\release\agent-ctl.exe workflow show .\docs\workflows\standard.toml
```

Стани мають унікальні ID з малих латинських літер, цифр, `_` або `-`,
назви та категорії `pending`, `active`, `blocked` або `done`. Кожен перехід
має посилатися на наявні стани й бути унікальним; усі стани мають бути
досяжні з `initial`. Дозволено повертатися до попереднього стану.
Необов'язкові `steps` — пояснення, а не виконувані перевірки. Невідомі поля,
зокрема правила погодження, відхиляються. `revision` — непорожня позначка,
а не перевірений незмінний знімок.

Екземпляр зберігається в окремому TOML-файлі. `start` не перезаписує наявний
файл. Екземпляр містить ID і ревізію процесу, SHA-256 точного вмісту
визначення та поточний стан. Після редагування визначення екземпляр стає
застарілим; ця версія вимагає створити новий і не переносить стан. Перехід
атомарно замінює файл для читачів і змінює лише поточний стан, але гарантії
збереження після знеструмлення немає. Для одного екземпляра використовуйте
одного записувача: одночасні переходи не координуються.

CLI виконує оголошену зміну стану, але не виконує текстові `steps`, не
підтверджує погодження людини, не запускає команди й не змінює статус картки.
Переходи запускаються вручну. Спробуйте на тимчасовому екземплярі:

```powershell
.\agent-ctl\target\release\agent-ctl.exe workflow start .\docs\workflows\lite.toml .\lite-instance.toml
.\agent-ctl\target\release\agent-ctl.exe workflow status .\docs\workflows\lite.toml .\lite-instance.toml
.\agent-ctl\target\release\agent-ctl.exe workflow transition .\docs\workflows\lite.toml .\lite-instance.toml micro
```

Щоб побачити помилку перевірки визначення, замініть ціль переходу на
невідомий ID у його копії. Спробуйте також валідний ID, але не оголошене
ребро: команда відхилить його, а стан залишиться незмінним.
Процес іще не прив'язаний до картки, а погодження не забезпечене.

<a id="agent-ctl-board-examples"></a>
### Дошка (`board`)

```text
agent-ctl board snapshot --json
```

Команда друкує один JSON-документ з усіма картками задач і бронюваннями. Вона нічого не записує, зокрема й індекс Git. Прапорець `--json` обов'язковий. Документ має `version: 1`.

- Кожна картка має одну колонку: `done`, `needs_you`, `in_progress`, `next` або `backlog`.
- `needs_you` має причину: `accept`, `question`, `blocked`, `claim_expired` або `claim_unreadable`.
- Бронювання, яке не вдалося прочитати, не приховує решту. Діагностика `claim_unreadable` називає його задачу та Git ref.
- `claim.agent` - це ім'я агента або `null`, якщо агент себе не назвав.
- `in_progress` з `unclaimed: true` означає, що за карткою робота триває, але активного бронювання немає.
- `next` - це картка `ready` без блокерів. Відсутня залежність є блокером.
- Усі картки поточного worktree враховуються. Картка з іншого worktree враховується лише тоді, коли вона там змінилася після спільної бази злиття з поточною гілкою.
- Картку надає worktree, якому належить активне бронювання. Без нього перемагає найдалі просунутий статус. Діагностика `card_differs` повідомляє про різні статуси.
- `diagnostics` перелічує проблеми. `complete: false` означає, що частину даних не вдалося прочитати.
- Знімок охоплює один локальний клон і його worktree. Інших клонів і хмарних копій він не бачить.

#### Локальна сторінка (`board serve`)

```text
agent-ctl board serve [--port <N>] [--no-open]
```

Команда показує дошку на сторінці в браузері. Вона друкує посилання й відкриває його.

- `--port <N>` задає порт. Типове значення `0`: система сама обирає вільний порт.
- `--no-open` не запускає браузер.
- Сторінка показує, що чекає на вас, що зараз у роботі і що далі. Беклог і завершені задачі згорнуті. Картка відкриває подробиці та свій файл. Пошук охоплює всі розділи. Мова сторінки українська або англійська, за мовою браузера.
- Сторінка лише для читання. Вона не змінює карток, бронювань чи даних Git.
- Сторінка локальна. Вона слухає лише `127.0.0.1` і працює без мережі.
- Відкривайте її за надрукованим посиланням. У посиланні є ключ цього запуску. Після перезапуску потрібне нове посилання.
- Поки сторінку видно, вона перевіряє, чи є нові дані.
- Щоб зупинити сервер, натисніть Ctrl+C.
- Сторінка, як і знімок, охоплює один локальний клон і його worktree.
- Хибний аргумент завершує команду з кодом `2`. Каталог без репозиторію Git, нечитна конфігурація або зайнятий порт завершують її з кодом `1`.

### Журнал рішень (`decision`)

У `lite` з увімкненим журналом перевірте його та додайте рішення:

```powershell
agent-ctl decision validate
agent-ctl decision add --title "Validate inputs" --rationale "Fail early" --rejected "Validate later" --status proposed
```

Copier update не створює, не змінює і не видаляє журнал або його лічильник. Якщо ви вмикаєте журнал у наявному проєкті, де ніколи не виділяли ID рішень, явно ініціалізуйте його командою `agent-ctl decision init --confirm-no-previous-ids`. Не використовуйте її замість втраченого лічильника: видалені ID неможливо відновити з наявних файлів. Якщо старий журнал уже існує, скористайтеся міграцією.

Рішення мають зростаючі ID та лічильник `.github/decision-sequence.toml`. Не видаляйте й не зменшуйте лічильник: видалені ID неможливо відновити з наявних файлів. Відсутній або пошкоджений лічильник — помилка. Claim задачі та блокування журналу незалежні; блокування координує лише учасників протоколу в одному worktree. Між окремими worktree або клонами можливі конфлікти.

Перевірка охоплює активний журнал, записи рішень або ADR у `docs/archive/`, назви яких містять `decision` або дорівнюють `adr`, і Markdown-файли в `docs/adr/` та `docs/ADR/`. Інші записи архіву ігноруються; ID поза цими місцями не перевіряються. Ручне редагування не використовує блокування CLI. Перед злиттям переглядайте зміни та розв’язуйте конфлікти.

Для старої чотириколонкової таблиці англійською чи українською явно створіть і перевірте локальний план:

```powershell
agent-ctl decision migrate plan .decision-migration.toml
agent-ctl decision migrate preview .decision-migration.toml
agent-ctl decision migrate apply .decision-migration.toml --confirm <SHA256_FROM_PREVIEW>
```

Перевірте редагований TOML-план перед переглядом. Старі записи типово мають стан `unknown`; для вручну перевіреного стану вкажіть `reviewed = true`. Підтвердьте точний хеш із перегляду. Якщо входи змінилися, потрібен новий план. Застосування залишає резервну копію і записує результати в план; перегляньте обидва перед видаленням чи комітом. Якщо операція повідомила про частковий результат, перед відновленням перевірте журнал, лічильник, резервну копію та підготовлений файл; не повторюйте команду наосліп і не використовуйте зарезервовані ID повторно. Copier update не виконує цю міграцію.

<a id="agent-ctl-hook-privacy-lesson-examples"></a>
### Хуки, приватність та уроки (`hook`, `privacy`, `lesson`)

```text
agent-ctl hook session-start [--host <HOST>]
agent-ctl hook pre-tool-use [--host <HOST>]
agent-ctl hook normalize-lf (--staged | --worktree)
agent-ctl hook commit-msg <MESSAGE_FILE>
agent-ctl privacy --help
agent-ctl privacy scan [--staged] [--approve-git-identities <AUTHOR_AND_COMMITTER>]
agent-ctl lesson list
agent-ctl lesson add --symptom <TEXT> --assumption <TEXT> --check <TEXT> --test <TEXT>
```

| Команда | Що робить |
|---|---|
| `hook session-start` | Подає агенту стислий контекст на старті: поточна гілка, `linked_worktree`, активні `[CLAIMED]` та готові задачі. |
| `hook pre-tool-use` | Читає JSON виклику термінала зі `stdin` (працює `fail-closed` при пошкодженому `harness.toml`). Блокує: іменні вбивства процесів (`Stop-Process -Name`, `taskkill /IM`, `pkill`, `killall`), мутації `git stash`, несанкціоновані `git push`/`fetch`, примусове перемикання на `protected_branches`, їх перестворення чи видалення (звичайний `git switch main` дозволено) та патерни з `deny_rules` (зокрема `terraform destroy` і `apply -auto-approve`). За `interactive_approval = true` перевірка Git remote натомість запитує погодження; див. нижче. |
| `hook normalize-lf` | Атомарно конвертує `CRLF -> LF` у текстових файлах, не чіпаючи бінарники, симлінки та `.bat`/`.cmd` скрипти. |
| `hook commit-msg` | Видаляє trailers співавторства агентів з нового повідомлення коміту. `guardrails.include_copilot_coauthor = false` видаляє два точні trailers Copilot (Copilot CLI та coding agent, VS Code). `guardrails.include_agent_coauthors = false` видаляє рядки `Co-authored-by` у будь-якому регістрі з адресою `noreply` на `anthropic.com` (Claude Code), `noreply` на `openai.com` (Codex), `cursoragent` на `cursor.com` (Cursor) або `aider` на `aider.chat` (Aider); ім'я може бути різним, бо може містити назву моделі. Значення `true` залишає відповідні trailers. Інші trailers, рядки `Generated with` та наявна історія комітів залишаються без змін. |
| `privacy scan` | Локально й евристично перевіряє відстежувані та неігноровані файли робочого дерева або Git-об’єкти індексу з `--staged` на конкретні ризики витоку: заборонені `.env`-файли, підозрілі посилання на змінні середовища, локальні шляхи користувача, приватні IPv4-адреси, окремі шаблони тексту, схожого на дані Git-авторства, а в staged-режимі — Git-ідентичності. Про помилки сканування повідомляється явно. |
| `lesson list` / `add` | Веде структурований список нетривіальних помилок і регресійних перевірок у `docs/lessons.md`. |

Це вузький локальний запобіжник, а не універсальний сканер секретів чи персональних даних. Він не шукає довільні API-ключі, токени провайдерів, приватні ключі або загальні категорії PII на кшталт імен і телефонів; його правила — евристики для вибраних текстових форматів, а не повна класифікація чутливих даних. Перевірка не надсилає вміст назовні й не перевіряє, чи credentials активні. Якщо потрібне ширше виявлення credentials або PII, використовуйте окремий спеціалізований інструмент, наприклад [Gitleaks](https://github.com/gitleaks/gitleaks) для секретів або [Microsoft Presidio](https://github.com/data-privacy-stack/presidio) для PII. Ці інструменти доповнюють, а не замінюють перевірки локальних шляхів і Git-ідентичностей у `agent-ctl`.

До знахідок у вмісті додається ID відповідного правила. Якщо сканер повідомляє про знахідки, він також пропонує запустити `agent-ctl privacy --help`. У разі хибного спрацювання запустіть цю команду довідки та попросіть користувача перевірити знахідку й причину перед додаванням винятку.

#### Маркери придушення знахідок приватності

Щоб придушити знахідки у вузько визначеній ділянці, використовуйте парні окремі рядки-маркери. Початковий маркер має форму `privacy-scan: ignore-start -- <причина>`; `<причина>` має містити принаймні один непробільний символ. Кінцевий маркер — `privacy-scan: ignore-end`. Маркер має займати весь звичайний рядок або рядок-коментар; підтримуються обрамлення коментарів `#`, `//`, `--`, `;`, `<!-- -->` і `/* */` (наприклад, `<!-- privacy-scan: ignore-start -- згенерований тестовий приклад -->`).

Використовуйте синтаксис коментарів, допустимий у форматі файлу. Формати без коментарів, як-от JSON, не підтримують такі маркери без порушення формату.

<!-- privacy-scan: ignore-start -- Explanation of scanner heuristics, not credentials -->
Рядки з маркерами не входять до придушеної ділянки й продовжують перевірятися. Усі знахідки у вмісті між коректною парою придушуються, зокрема евристики `.env` і секретів. Це не приховує відхилення файлу на рівні `.env` або знахідки Git-ідентичностей. Некоректні чи невідомі директиви, вкладені пари, кінцевий маркер без пари та незакритий початковий маркер спричиняють явну знахідку й вимикають придушення маркерами в цьому файлі; винятки за хешем діють незалежно. Вміст робочого дерева та індексу перевіряється у звичайному режимі; придушення не змінює, який саме вміст сканує цей режим.
<!-- privacy-scan: ignore-end -->

Придушення робить справжні чутливі дані в цій ділянці невидимими для перевірок вмісту. Зводьте кожну ділянку до мінімуму та перевіряйте і причину, і вміст.

**Приклад PowerShell:** масив аргументів Git містить `@` і назву команди, тому евристика може помилково визначити рядок як адресу автора. Це лише аргументи для показу довідки:

```powershell
# privacy-scan: ignore-start -- Git help arguments, not an author email
$gitArguments = @('commit', '--help')
# privacy-scan: ignore-end
& git @gitArguments
```

**Приклад Python:** тест перевіряє файл-зразок на відсутність слова `token`, а не зберігає секрет:

```python
from pathlib import Path

def test_example_has_no_token() -> None:
    # privacy-scan: ignore-start -- Test checks a sample file, not a credential
    assert "token" not in Path(".env.example").read_text(encoding="utf-8")
    # privacy-scan: ignore-end
```

Маркери розміщують у самому файлі навколо хибного спрацювання, кожен на окремому рядку. Усе поза парою перевіряється як раніше; для перевірки вмісту коміту додайте змінений файл до індексу й запустіть `agent-ctl privacy scan --staged`.

#### Винятки для вмісту в `.github/harness.toml`

Для перевіреного хибного спрацювання, яке неможливо позначити маркерами безпосередньо у файлі, додайте виняток за хешем вмісту. Кожен запис `[[privacy.exceptions]]` задає один шлях відносно кореня репозиторію, одне підтримуване правило та одне точне вікно суміжних рядків. Цей приклад відповідає рядку з масивом аргументів у прикладі PowerShell вище:

```toml
[[privacy.exceptions]]
path = "scripts/help.ps1"
rule = "possible-commit-author-or-private-email"
line_count = 1
sha256 = "38da7cc0509365ef2c29abca7a20dae80107d1787c4fed8b3a513179820948d8"
reason = "Git help arguments, not an author email"
```

<!-- privacy-scan: ignore-start -- Rule and boundary documentation, not credentials -->
Підтримувані ID правил: `secret-like-env-reference`, `local-absolute-user-path`, `private-network-address` і `possible-commit-author-or-private-email`. `path` має бути точним шляхом відносно кореня репозиторію; регулярні вирази, шаблони шляхів і глобальні ігнорування не підтримуються. `line_count` має бути від 1 до 100. Хеш SHA-256 обчислюється від точних байтів UTF-8 суміжних рядків, з’єднаних LF, без кінцевого LF. CRLF нормалізується до LF; решта пробілів і символів пробілу зберігається. Виняток діє лише тоді, коли відповідне вікно зустрічається рівно один раз. Застарілий хеш або кілька збігів призводять до знахідки й fail-closed поведінки. Інші правила продовжують перевіряти цей фрагмент. Перевірки `.env` на рівні файлів і Git-ідентичностей не придушуються.
<!-- privacy-scan: ignore-end -->

Якщо змінено staged-версію `.github/harness.toml`, цільові файли винятків також перевіряються з Git-індексу, навіть якщо самі цільові файли не змінені. Це гарантує, що staged-конфігурація перевіряється разом із вмістом, який потрапить до коміту.

Сканер обчислює хеші фрагментів лише для файлів, на які налаштовано винятки. Без винятків він не хешує фрагменти.

Хеш не анонімізує фрагмент: короткий передбачуваний вміст можна вгадати, а сам фрагмент залишається у файлі. Не додавайте секрети до винятку чи його причини. Перед додаванням винятку людина має перевірити і сам фрагмент, і причину. Щоб обчислити хеш прикладу без додавання кінцевого рядка, з’єднайте байти та передайте їх безпосередньо до хеш-функції:

```python
import hashlib

# privacy-scan: ignore-start -- Git help arguments, not an author email
fragment = b"$gitArguments = " + b"@(" + b"'commit', '--help')"
# privacy-scan: ignore-end
print(hashlib.sha256(fragment).hexdigest())
```

Для відповідного правила `approval_rules` змінна `approval_required_env` (типово: `AGENT_APPROVED_LIVE_OPERATION`) підтверджує дозвіл лише тоді, коли її значення є підрядком команди без урахування регістру та має щонайменше 8 символів. Значення `1` не надає дозвіл. Спочатку запитайте користувача, потім задайте змінній схвалену фразу з команди.

Установіть `guardrails.interactive_approval = true`, щоб повернути нативне рішення `ask` замість відхилення команд, які потребують погодження за правилом або перевіркою Git remote. Типове значення — `false`; інші жорсткі заборони та некоректні правила й надалі блокують команду. Інтерактивний запит перевірено в Copilot CLI, але не у VS Code. Неінтерактивний тест CLI відхилив `ask`; [документація GitHub](https://docs.github.com/en/copilot/reference/hooks-reference#pretooluse-decision-control) описує таку саму поведінку для CLI autopilot і хмарних сесій.

`--staged` перевіряє вміст індексу, а не копії у робочому дереві. Сканер приймає ефективні ідентичності автора й комітера без підтвердження, якщо обидві відповідають локальним для репозиторію `user.name` і `user.email`. Якщо змінна середовища змінює будь-яку ідентичність або відповідної локальної конфігурації немає, сканер повідомляє про знахідку приватності, якщо одноразовий виклик не містить `--approve-git-identities "Author: Точне Ім’я <точна-пошта>; Committer: Точне Ім’я <точна-пошта>"`. Значення має точно збігатися з обома ідентичностями, які використає Git, включно з перевизначеннями `GIT_AUTHOR_*` та `GIT_COMMITTER_*`. Це підтвердження стосується лише ідентичностей і не приховує знахідки у вмісті файлів.

Згенерований pre-commit hook необов’язково читає `AGENT_APPROVED_GIT_IDENTITIES` і передає його одним аргументом. Локальні для репозиторію ідентичності, що збігаються з ефективними, не потребують підтвердження. Для інших ідентичностей задайте точне значення автора й комітера для одного схваленого коміту; якщо змінна відсутня або порожня, hook блокує коміт через знахідку ідентичності. Надавайте змінну лише для одного виклику (наприклад, POSIX: `AGENT_APPROVED_GIT_IDENTITIES='Author: ...; Committer: ...' git commit`). Якщо ви задали або експортували її постійно, одразу після коміту очистьте її (`unset AGENT_APPROVED_GIT_IDENTITIES` у POSIX; `Remove-Item Env:\AGENT_APPROVED_GIT_IDENTITIES` у PowerShell).

<a id="agent-ctl-stitch-examples"></a>
### Робота з UI-макетами Google Stitch (`stitch`)

```text
agent-ctl stitch extract <EXTRACTED_DIR> [--out <OUT_DIR>]
agent-ctl stitch validate-svg <SVG_FILE_OR_DIR>
agent-ctl stitch ui-bench --reference <IMG> --candidate <IMG> --out <HTML> [--title <TEXT>]
```

- `stitch extract` витягує з експорту Stitch рендери `screen.png`, окремі `.svg`, SVG-блоки з Markdown і Base64-іконки з `code.html`.
- `stitch validate-svg` перевіряє коректність `<svg>`, наявність `viewBox` і відсутність шрифтозалежних тегів `<text>`.
- `stitch ui-bench` збирає однофайловий HTML-стенд порівняння макета з реалізацією (*Onion Skin / Split Curtain / Difference*).

### Налаштування Codex hooks

Параметр `--host` приймає `auto`, `copilot`, `claude`, `codex` або `opencode`. Типове `auto` зберігає наявне визначення формату. `codex` явно задає вкладену відповідь і канонічний shell input; це не додає native hooks до OpenCode.

Окремий `.codex/hooks.json` не потребує сусіднього config-файла. Авторизацію й моделі налаштовуйте на рівні користувача. Використовуйте відповідну збірку `agent-ctl`, а потім перегляньте й довірте hooks у Codex. Тести шаблону не замінюють перевірку цього кроку в клієнті.
