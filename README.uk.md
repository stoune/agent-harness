# Набір інструментів для агентної розробки з усталеними підходами (`agent-harness`)

> **[Canonical English Documentation (README.md)](./README.md)** | **[Технічний довідник (docs/reference.uk.md)](./docs/reference.uk.md)** | **[Журнал рішень (docs/decisions.md)](./docs/decisions.md)**
> **🇺🇦 Підтримайте Збройні сили України:** [Донатити на Повернись живим](https://savelife.in.ua/donate/)

[![Stand With Ukraine](https://raw.githubusercontent.com/vshymanskyy/StandWithUkraine/main/banner2-direct.svg)](https://vshymanskyy.github.io/StandWithUkraine/)

## Що це

`agent-harness` — це переносимий набір правил, захисних хуків, скілів та швидких перевірок для розробки з AI-агентами, який підключається до будь-якого репозиторію однією командою. Це підхід, який добре працює для мене.

Він об'єднує три речі:

- **Глобальні скіли в чаті** (`/bootstrap-harness`, `/task`, `/stitch-mockup-to-prd`) для швидкого підключення та планування задач без зайвої бюрократії;
- **Модульний шаблон проєкту (`Copier`)**, який додає лише файли під ваш стек і безпечно оновлюється у майбутньому;
- **Швидку локальну утиліту `agent-ctl`**, яка веде задачі без конфліктів у Git, перевіряє секрети й блокує небезпечні команди термінала.

---

## Для чого потрібно

- **Не копіювати `AGENTS.md` та хуки вручну між проєктами.** Підключіть готовий стандарт однією командою, а нові покращення підтягуйте через `copier update` без втрати локальних правил репозиторію.
- **Жодного «сміття» з чужих стеків.** Kotlin, Rust, TypeScript або Terraform-проєкт отримує виключно рідні інструкції та лінтери — без зайвих Python-скриптів, `pyproject.toml` чи `.venv`.
- **Простий воркфлоу без поділу на `PRD / RFC / ADR`.** Замість трьох видів документів діє адаптивний підхід: дрібний баг правиться одразу в чаті без нових файлів, нова фіча описується **однією короткою карткою** `docs/tasks/<ID>.md` через `/task`, а важливий технічний вибір записується **одним рядком** у таблицю `docs/decisions.md`.
- **Паралельна робота кількох агентів без Git-конфліктів.** Кожна задача живе у власному файлі `docs/tasks/<ID>.md`, тому паралельні сесії або різні `git worktree` не перезаписують один спільний план.
- **Локальний захист від руйнівних дій.** Хуки зупиняють небезпечні виклики (`terraform destroy`, вбивство процесів за іменем, несанкціонований `git push`, коміт токенів чи ключів) за мілісекунди та без прив'язки до хмарного CI.

---

## Як почати використовувати

### 1. Встановіть один раз на свою машину

**Windows (PowerShell):**

```powershell
.\scripts\Install-Harness.ps1 -EnsureCopier
```

*(Якщо на машині не встановлено Rust чи Visual Studio Build Tools, запустіть `.\scripts\Install-Harness.ps1 -BuildMode Docker -EnsureCopier` — скрипт збере нативний `agent-ctl.exe` у разовому контейнері.)*

**Linux / macOS / WSL:**

```sh
sh ./scripts/install-harness.sh
```

Переконайтеся, що директорія `~/.cargo/bin` додана у ваш `PATH`.

### 2. Підключіть харнес до свого проєкту

Відкрийте новий або наявний репозиторій у вашій IDE чи термінальному агенті та введіть у чаті:

```text
/bootstrap-harness
```

Агент сам розпізнає стек проєкту, узгодить вибрані модулі й згенерує потрібні файли.
*(Альтернатива без чату — прямо з термінала: `copier copy --trust <шлях-або-git-url-до-agent-harness> .`)*

Після первинної генерації один раз запустіть швидкі перевірки, щоб активувати локальні `.githooks`:

```powershell
# Windows
.\scripts\Invoke-FastGates.ps1
```

```sh
# Linux / macOS / WSL
sh ./scripts/fast-gates.sh
```

### 3. Працюйте щодня за спрощеним флоу

| Сценарій | Як це працює |
| --- | --- |
| **Дрібна правка або багфікс (`1–2` файли)** | Просто напишіть запит у чат — агент покаже план на 3 рядки і внесе зміни без жодних файлів у `docs/` |
| **Нова фіча** | Викличте `/task <ідея>` — агент поставить 2–3 прості питання і створить **одну** коротку картку `docs/tasks/<ID>.md` (замість окремих `PRD + RFC`) |
| **Вивчення технології** | Оберіть `workflow_mode=learn` і треки Git, Docker, C, Python, Rust або Zig; використовуйте `/learn-init`, `/lab`, `/hint` та `/check` |
| **Технічний вибір (бібліотека / БД / межа шарів)** | Додається **1 рядок** у таблицю `docs/decisions.md` (замість окремих ADR-файлів) |
| **Робота з UI-макетом (Stitch / скріншот)** | `/stitch-mockup-to-prd` та візуальне порівняння у вбудованому HTML-стенді |
| **Перевірка проєкту перед комітом** | `.\scripts\Invoke-FastGates.ps1` або `sh ./scripts/fast-gates.sh` |
| **Оновлення харнесу до нової версії** | `/bootstrap-harness` або `copier update --trust --defaults` |
| **Перегляд завдань у Copilot** | Попросіть агента відкрити канву **Project Tasks** (ID: `agent-harness-project-tasks`) |

---

### Канва завдань проєкту

Канва показує картки з `docs/tasks/`. Щоб змінити статус, виберіть його в картці й натисніть **Зберегти**; щоб побачити зовнішні зміни, натисніть **Оновити список**. Зміни записуються в Markdown-картку. Якщо канви немає у списку, перезавантажте розширення або почніть нову сесію Copilot.

Це нативна канва для середовищ із підтримкою Copilot SDK Extensions. OpenCode не відкриває її автоматично; у ньому можна переглядати й редагувати картки безпосередньо в `docs/tasks/`.

При `agent_targets=opencode` згенерований `.opencode/opencode.json` підключає project skills та файли інструкцій. OpenCode завантажує налаштовані файли інструкцій у кожній сесії та не застосовує їхні метадані `applyTo` для вибору інструкцій за файлами. Запускайте OpenCode з кореня репозиторію; сумісність tool hooks поки не входить до цього профілю.

### Локальна Gemma 4 E2B на Intel Mac (опційно)

Для Intel Mac можна використати [Unsloth Studio](https://unsloth.ai/docs/new/studio/install): документація Unsloth зазначає підтримку Intel macOS 12+ і GGUF inference через llama.cpp без GPU. Це не Docker Model Runner. Підтримка конкретної конфігурації Late 2013 з OpenCore Legacy Patcher тут не перевірена.

1. Встановіть Unsloth Studio за [офіційною інструкцією](https://unsloth.ai/docs/new/studio/install).
2. Із кореня цього репозиторію запустіть один із режимів:

```sh
# Відкрити Unsloth Studio з Gemma 4 E2B:
sh ./scripts/run-gemma4-e2b-studio.sh

# Запустити OpenCode із Gemma 4 E2B:
sh ./scripts/run-gemma4-e2b-opencode.sh
```

Скрипти використовують `unsloth/gemma-4-E2B-it-qat-GGUF:UD-Q4_K_XL` — 4-bit QAT GGUF, що підходить для обмеженої пам'яті. Для режиму OpenCode потрібен встановлений OpenCode CLI; `--disable-tools` вимикає інструменти на стороні Unsloth, щоб OpenCode міг застосовувати власні інструменти для роботи з файлами. Для іншої моделі можна задати змінну `UNSLOTH_MODEL`.

На CPU генерація може бути повільною, а довгий контекст збільшує використання пам'яті. Перевірте доступну пам'ять і швидкість на своєму Mac; ці скрипти не підтверджують сумісність OCLP чи продуктивність конкретної моделі Late 2013. Докладніше: [Gemma 4 для Unsloth](https://unsloth.ai/docs/models/gemma-4) та [підключення OpenCode](https://unsloth.ai/docs/integrations/opencode).

## Підтримувані стеки та клієнти агентів

- **Модулі стеків:** Kotlin (`JVM` та `Android`), Rust, Python, TypeScript / Web, Infrastructure as Code (`Terraform` / `Terragrunt` / `YAML`), а також UI-інструменти (`Google Stitch` + автономний HTML-стенд порівняння верстки).
- **Навчальні треки:** опційні плани для початківців із Git, Docker, C, Python, Rust та Zig із практичними вправами й перевіркою розуміння.
- **Клієнти агентів:** GitHub Copilot, Claude Code, Codex, Antigravity, OpenCode.

---

## Деталі та довідкові матеріали

Цей репозиторій також ведеться за власним спрощеним `lite`-воркфлоу без поділу на `PRD / RFC / ADR`:

- **[Технічний довідник (docs/reference.uk.md)](./docs/reference.uk.md)** — схема рівнів, повна таблиця прапорців `copier.yml`, CLI-приклади під кожен стек та довідник команд і хуків `agent-ctl`.
- **[Журнал рішень (docs/decisions.md)](./docs/decisions.md)** — ключові архітектурні рішення проєкту та причини їх вибору в одній таблиці.
- **[Поточний план задач (docs/roadmap.md)](./docs/roadmap.md)** — індекс карток із `docs/tasks/`.

### Самотестування репозиторію (для розробників харнесу)

```powershell
# Збірка agent-ctl зі строгим Clippy та unit/integration тестами
.\scripts\Build-AgentCtl.ps1 -Clippy -Test

# Повний E2E-тест генерації шаблону, хуків та copier update
.\scripts\Test-HarnessE2E.ps1          # Windows
# sh ./scripts/test-harness-e2e.sh     # Linux / macOS / WSL
```

## Ліцензія

[MIT](./LICENSE)

## Підтримка України 🇺🇦

Україна захищається від повномасштабного вторгнення. Якщо можете, підтримайте
Збройні сили України, зробивши пожертву на
[Повернись живим](https://savelife.in.ua/donate/).

Слава Україні! Героям слава! (Glory to Ukraine! Glory to the Heroes!)
