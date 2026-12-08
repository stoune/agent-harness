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
    .checkbox-control { display: inline-flex; align-items: center; gap: .4rem; }
    .checkbox-control input { width: 1rem; height: 1rem; accent-color: Highlight; }
    :focus-visible { outline: 3px solid Highlight; outline-offset: 2px; }
    #message { min-height: 1.5em; }
    #message[data-error="true"] { border-inline-start: .25rem solid currentColor; padding-inline-start: .5rem; font-weight: 600; }
    #last-refresh { color: GrayText; }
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
    <p id="last-refresh">Останнє успішне оновлення: ще не було.</p>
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
    const refreshButton = document.querySelector("#refresh");
    const lastRefresh = document.querySelector("#last-refresh");
    const pendingSelections = new Map();
    const activeSaves = new Set();
    let refreshing = false;

    function showMessage(text, isError = false) {
      message.textContent = text;
      message.dataset.error = String(isError);
    }

    async function requestJson(path, options) {
      const response = await fetch(path, options);
      let result;
      try {
        result = await response.json();
      } catch {
        throw new Error("Сервер повернув некоректну відповідь.");
      }
      if (!response.ok || result?.error) throw new Error(result?.error || "Запит не виконано.");
      return result;
    }

    function focusedControlKey() {
      const active = document.activeElement;
      return active instanceof HTMLElement ? active.dataset.focusKey : null;
    }

    function restoreFocus(key) {
      if (!key) return;
      const target = [...document.querySelectorAll("[data-focus-key]")]
        .find((element) => element.dataset.focusKey === key);
      (target && !target.disabled ? target : showDone).focus({ preventScroll: true });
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
      select.dataset.focusKey = "status:" + task.id;
      for (const [value, text] of Object.entries(statusLabels)) {
        const option = document.createElement("option");
        option.value = value;
        option.textContent = text;
        select.append(option);
      }
      select.value = pendingSelections.has(task.id) ? pendingSelections.get(task.id) : task.status;
      select.addEventListener("change", () => pendingSelections.set(task.id, select.value));
      const save = document.createElement("button");
      save.type = "button";
      save.textContent = "Зберегти";
      save.setAttribute("aria-label", "Зберегти статус для " + task.id);
      save.dataset.focusKey = "save:" + task.id;
      save.disabled = refreshing || activeSaves.size > 0;
      save.addEventListener("click", async () => {
        if (refreshing || activeSaves.size) return;
        const currentTask = tasks.get(task.id);
        if (!currentTask) return;
        const selectedStatus = select.value;
        activeSaves.add(task.id);
        refreshButton.disabled = true;
        renderTasks();
        showMessage("Збереження статусу " + task.id + "…");
        try {
          const updated = await requestJson("/api/tasks/status", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
              id: task.id,
              expectedStatus: currentTask.status,
              status: selectedStatus,
              expectedRevision: currentTask.revision
            })
          });
          tasks.set(updated.id, updated);
          if (pendingSelections.get(task.id) === selectedStatus) pendingSelections.delete(task.id);
          showMessage("Статус " + task.id + " оновлено.");
        } catch (error) {
          showMessage(error.message, true);
        } finally {
          activeSaves.delete(task.id);
          refreshButton.disabled = false;
          renderTasks();
        }
      });
      controls.append(label, select, save);
      article.append(controls);
      return article;
    }

    function renderTasks() {
      const focusKey = focusedControlKey();
      const query = filter.value.trim().toLocaleLowerCase();
      const selectedStatus = statusFilter.value;
      const visible = [...tasks.values()].filter((task) =>
        (!selectedStatus || task.status === selectedStatus)
        && (!hideCompleted.checked || task.status !== "done")
        && [task.id, task.title, task.summary].some((value) => String(value || "").toLocaleLowerCase().includes(query))
      );
      taskList.replaceChildren();
      const filtered = [...tasks.values()].filter((task) =>
        [task.id, task.title, task.summary].some((value) => String(value || "").toLocaleLowerCase().includes(query))
      );
      count.textContent = visible.length + " показано · " + filtered.length + " за фільтром · " + tasks.size + " загалом";
      if (!visible.length) {
        const empty = document.createElement("p");
        empty.className = "empty";
        empty.textContent = tasks.size ? "За вибраними фільтрами завдань немає." : "У docs/tasks/ ще немає карток.";
        taskList.append(empty);
      } else {
        for (const task of visible) taskList.append(makeTaskCard(task));
      }
      restoreFocus(focusKey);
    }

    async function refreshTasks() {
      if (refreshing || activeSaves.size) return;
      refreshing = true;
      refreshButton.disabled = true;
      renderTasks();
      showMessage("Завантаження завдань…");
      try {
        const result = await requestJson("/api/tasks");
        if (!Array.isArray(result)) throw new Error("Сервер повернув некоректний список завдань.");
        const refreshedIds = new Set();
        for (const task of result) {
          refreshedIds.add(task.id);
          tasks.set(task.id, task);
        }
        for (const id of tasks.keys()) {
          if (!refreshedIds.has(id)) {
            tasks.delete(id);
            pendingSelections.delete(id);
          }
        }
        renderTasks();
        const refreshedAt = new Date();
        const time = document.createElement("time");
        time.dateTime = refreshedAt.toISOString();
        time.textContent = refreshedAt.toLocaleString();
        lastRefresh.replaceChildren("Останнє успішне оновлення: ", time);
        showMessage("Список завдань оновлено.");
      } catch (error) {
        showMessage(error.message, true);
      } finally {
        refreshing = false;
        refreshButton.disabled = false;
        renderTasks();
      }
    }

    refreshButton.addEventListener("click", refreshTasks);
    filter.addEventListener("input", renderTasks);
    statusFilter.addEventListener("change", renderTasks);
    hideCompleted.addEventListener("change", renderTasks);
    refreshTasks();
  </script>
</body>
</html>`;
}
