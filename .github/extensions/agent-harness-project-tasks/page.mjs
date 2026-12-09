export function renderPage() {
    return `<!doctype html>
<html lang="uk">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Завдання проєкту</title>
  <style>
    :root { color-scheme: light dark; font: 14px/1.5 system-ui, sans-serif; }
    body { margin: 0; padding: 1.25rem; background: Canvas; color: CanvasText; }
    main { max-width: 1100px; margin: 0 auto; }
    header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: .75rem; }
    h1 { margin: 0; font-size: 1.6rem; }
    .toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: .6rem; margin: 1rem 0; }
    label { font-weight: 600; }
    input, select, button { font: inherit; }
    input, select { padding: .45rem .55rem; color: CanvasText; background: Canvas; border: 1px solid GrayText; border-radius: .35rem; }
    .checkbox-filter { display: inline-flex; align-items: center; gap: .35rem; }
    .checkbox-filter input { margin: 0; }
    button { padding: .45rem .75rem; color: ButtonText; background: ButtonFace; border: 1px solid GrayText; border-radius: .35rem; cursor: pointer; }
    button:disabled { cursor: wait; opacity: .65; }
    :focus-visible { outline: 3px solid Highlight; outline-offset: 2px; }
    #message { min-height: 1.5em; }
    #message[data-error="true"] { color: #b42318; }
    #task-list { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 300px), 1fr)); gap: .8rem; }
    article { border: 1px solid GrayText; border-radius: .55rem; padding: .9rem; }
    article h2 { margin: 0 0 .45rem; font-size: 1.05rem; overflow-wrap: anywhere; }
    article p { margin: .4rem 0; }
    .meta { color: GrayText; font-size: .9rem; }
    .status-control { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: .45rem; margin-top: .8rem; }
    .empty { grid-column: 1 / -1; padding: 1rem; border: 1px dashed GrayText; border-radius: .55rem; }
    @media (max-width: 520px) { body { padding: .8rem; } .status-control { grid-template-columns: 1fr; } }
  </style>
</head>
<body>
  <main>
    <header>
      <h1>Завдання проєкту</h1>
      <button id="refresh" type="button">Оновити список</button>
    </header>
    <div class="toolbar">
      <label for="filter">Фільтр завдань</label>
      <input id="filter" type="search" autocomplete="off" placeholder="ID, назва або опис">
      <label for="status-filter">Статус</label>
      <select id="status-filter">
        <option value="">Усі статуси</option>
      </select>
      <label class="checkbox-filter" for="hide-completed">
        <input id="hide-completed" type="checkbox" checked>
        Приховувати завершені
      </label>
      <span id="count"></span>
    </div>
    <p id="message" role="status" aria-live="polite" aria-atomic="true">Завантаження завдань…</p>
    <section id="task-list" aria-label="Картки завдань"></section>
  </main>
  <script>
    const statusLabels = {
      proposed: "Запропоновано",
      ready: "Готово до роботи",
      in_progress: "У роботі",
      blocked: "Заблоковано",
      local_accepted: "Прийнято локально",
      done: "Виконано",
      deferred: "Відкладено"
    };
    const tasks = new Map();
    const taskList = document.querySelector("#task-list");
    const message = document.querySelector("#message");
    const count = document.querySelector("#count");
    const filter = document.querySelector("#filter");
    const statusFilter = document.querySelector("#status-filter");
    const hideCompleted = document.querySelector("#hide-completed");

    for (const [value, text] of Object.entries(statusLabels)) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = text;
      statusFilter.append(option);
    }

    function showMessage(text, isError = false) {
      message.textContent = text;
      message.dataset.error = String(isError);
    }

    async function requestJson(path, options) {
      const response = await fetch(path, options);
      const result = await response.json();
      if (!response.ok) throw new Error(result.error || "Запит не виконано.");
      return result;
    }

    function makeTaskCard(task) {
      const article = document.createElement("article");
      const heading = document.createElement("h2");
      heading.textContent = task.id + " · " + task.title;
      article.append(heading);

      const summary = document.createElement("p");
      summary.textContent = task.summary;
      article.append(summary);

      const meta = document.createElement("p");
      meta.className = "meta";
      meta.textContent = "Пріоритет: " + task.priority + " · Оновлено: " + task.updated;
      article.append(meta);

      if (task.dependsOn.length) {
        const dependencies = document.createElement("p");
        dependencies.className = "meta";
        dependencies.textContent = "Залежить від: " + task.dependsOn.join(", ");
        article.append(dependencies);
      }

      const controls = document.createElement("div");
      controls.className = "status-control";
      const label = document.createElement("label");
      const select = document.createElement("select");
      const selectId = "status-" + task.id;
      label.htmlFor = selectId;
      label.textContent = "Статус";
      select.id = selectId;
      select.setAttribute("aria-label", "Статус для " + task.id);
      for (const [value, text] of Object.entries(statusLabels)) {
        const option = document.createElement("option");
        option.value = value;
        option.textContent = text;
        option.selected = value === task.status;
        select.append(option);
      }
      const save = document.createElement("button");
      save.type = "button";
      save.textContent = "Зберегти";
      save.addEventListener("click", async () => {
        save.disabled = true;
        showMessage("Збереження статусу " + task.id + "…");
        try {
          const updated = await requestJson("/api/tasks/status", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
              id: task.id,
              expectedStatus: task.status,
              status: select.value
            })
          });
          tasks.set(updated.id, updated);
          renderTasks();
          showMessage("Статус " + task.id + " оновлено.");
        } catch (error) {
          showMessage(error.message, true);
        } finally {
          save.disabled = false;
        }
      });
      controls.append(label, select, save);
      article.append(controls);
      return article;
    }

    function renderTasks() {
      const query = filter.value.trim().toLocaleLowerCase();
      const selectedStatus = statusFilter.value;
      const visible = [...tasks.values()].filter((task) =>
        (!selectedStatus || task.status === selectedStatus)
        && (!hideCompleted.checked || task.status !== "done")
        && [task.id, task.title, task.summary].some((value) => value.toLocaleLowerCase().includes(query))
      );
      taskList.replaceChildren();
      count.textContent = visible.length + " з " + tasks.size + " завдань";
      if (!visible.length) {
        const empty = document.createElement("p");
        empty.className = "empty";
        empty.textContent = tasks.size ? "За вибраними фільтрами завдань немає." : "У docs/tasks/ ще немає карток.";
        taskList.append(empty);
        return;
      }
      for (const task of visible) taskList.append(makeTaskCard(task));
    }

    async function refreshTasks() {
      showMessage("Завантаження завдань…");
      try {
        const result = await requestJson("/api/tasks");
        tasks.clear();
        for (const task of result) tasks.set(task.id, task);
        renderTasks();
        showMessage("Список завдань оновлено.");
      } catch (error) {
        showMessage(error.message, true);
      }
    }

    document.querySelector("#refresh").addEventListener("click", refreshTasks);
    filter.addEventListener("input", renderTasks);
    statusFilter.addEventListener("change", renderTasks);
    hideCompleted.addEventListener("change", renderTasks);
    refreshTasks();
  </script>
</body>
</html>`;
}
