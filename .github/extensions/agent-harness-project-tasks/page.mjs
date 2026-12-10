export function renderPage() {
    return `<!doctype html>
<html lang="uk">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Завдання проєкту</title>
  <style>
    :root { color-scheme: light; font-family: "Segoe UI", Arial, sans-serif; color: #111; background: #e4e4df; }
    * { box-sizing: border-box; }
    body { margin: 0; background-image: radial-gradient(#c4c4bd .6px, transparent .6px); background-size: 3px 3px; }
    main { width: min(1400px, calc(100% - 44px)); margin: 22px auto 30px; padding: 24px; border: 2px solid #111; background: #fafaf7; box-shadow: 5px 5px 0 #fafaf7, 7px 7px 0 #111, 11px 11px 0 #fafaf7, 13px 13px 0 #111; }
    .page-header { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin: -12px -12px 24px; padding: 8px; border: 2px solid #111; background: repeating-linear-gradient(to bottom, #111 0 1px, #fafaf7 1px 4px); }
    .page-header > div { min-width: 0; padding: 5px 10px; background: #fafaf7; }
    .eyebrow { margin: 0 0 4px; font: 700 .7rem "Courier New", monospace; letter-spacing: .06em; text-transform: uppercase; }
    h1 { margin: 0; font-size: clamp(1.6rem, 3vw, 2.2rem); letter-spacing: -.05em; line-height: 1.05; }
    .subheading { margin: 7px 0 0; font-size: .9rem; }
    input, select, button { min-height: 40px; border: 1px solid #111; border-radius: 0; font: inherit; }
    button { padding: 8px 14px; border: 2px solid #111; color: #fafaf7; background: #111; cursor: pointer; font-weight: 700; }
    button:hover:not(:disabled) { color: #111; background: #fafaf7; }
    button.secondary { color: #111; background: #fafaf7; }
    button.secondary:hover:not(:disabled) { color: #fafaf7; background: #111; }
    button:disabled { cursor: wait; opacity: .6; }
    input, select { padding: 8px 10px; color: #111; background: #fff; }
    :focus-visible { outline: 3px solid #111; outline-offset: 3px; }
    .toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; padding: 16px; margin-bottom: 12px; border: 2px solid #111; background: #f1f1ec; }
    .toolbar label { font-size: .85rem; font-weight: 700; }
    .toolbar input[type="search"] { flex: 1; min-width: min(200px, 100%); }
    .checkbox-control { display: inline-flex; align-items: center; gap: 6px; }
    .checkbox-control input { min-height: 0; width: 1rem; height: 1rem; accent-color: #111; }
    #count, #last-refresh { font: 700 .75rem "Courier New", monospace; }
    #count { padding: 7px 9px; color: #fafaf7; background: #111; }
    #message { min-height: 1.5em; font-size: .85rem; }
    #message[data-error="true"] { padding: 12px; border: 2px solid #111; border-left-width: 8px; color: #111; background: #fff; font-weight: 700; }
    #task-list { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(250px, 1fr); align-items: start; gap: 14px; overflow-x: auto; padding: 2px 2px 12px; border-top: 2px solid #111; }
    .column { min-height: 180px; margin-top: 12px; padding: 0 10px 10px; border: 1px solid #111; background: #efefea; }
    .column h2 { display: flex; justify-content: space-between; gap: 8px; margin: 0 -10px 10px; padding: 10px; color: #fafaf7; background: #111; font-size: .95rem; }
    .column-count { font: 700 .8rem "Courier New", monospace; }
    .column-list { display: grid; gap: 10px; }
    article { padding: 12px; border: 1px solid #111; background: #fafaf7; box-shadow: 3px 3px 0 #111; }
    article h3 { margin: 0 0 6px; font-size: 1rem; line-height: 1.2; overflow-wrap: anywhere; }
    article h3 a { color: inherit; text-decoration: none; }
    article h3 a:hover { text-decoration: underline; }
    .task-id { font: 700 .75rem "Courier New", monospace; }
    article p { margin: 10px 0 0; font-size: .9rem; line-height: 1.4; overflow-wrap: anywhere; }
    article p.meta { font: .75rem/1.4 "Courier New", monospace; }
    .status-control { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: center; gap: 8px; margin-top: 10px; }
    .status-control label { grid-column: 1 / -1; font-size: .82rem; font-weight: 700; }
    .empty { margin: 0; padding: 12px 2px; color: #444; font-size: .9rem; }
    @media (max-width: 760px) {
      main { width: calc(100% - 28px); margin: 14px auto 24px; padding: 16px; box-shadow: 4px 4px 0 #fafaf7, 6px 6px 0 #111; }
      .page-header { margin: -7px -7px 18px; }
      .toolbar { align-items: stretch; }
      .toolbar input[type="search"] { flex-basis: 100%; }
    }
  </style>
</head>
<body>
  <main>
    <header class="page-header">
      <div>
        <p class="eyebrow">docs/tasks</p>
        <h1>Дошка задач</h1>
        <p class="subheading">Картки зберігаються у файлах репозиторію.</p>
      </div>
      <button id="refresh" class="secondary" type="button">Оновити</button>
    </header>
    <div class="toolbar">
      <label for="filter">Фільтр завдань</label>
      <input id="filter" type="search" autocomplete="off" placeholder="ID, назва або опис">
      <label for="status-filter">Статус</label>
      <select id="status-filter">
        <option value="">Усі статуси</option>
      </select>
      <label class="checkbox-control" for="hide-completed">
        <input id="hide-completed" type="checkbox" checked>
        Приховувати завершені
      </label>
      <span id="count"></span>
    </div>
    <p id="last-refresh">Останнє успішне оновлення: ще не було.</p>
    <p id="message" role="status" aria-live="polite" aria-atomic="true">Завантаження завдань…</p>
    <section id="task-list" aria-label="Завдання за статусами"></section>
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
      (target && !target.disabled ? target : hideCompleted).focus({ preventScroll: true });
    }

    function makeTaskCard(task) {
      const article = document.createElement("article");
      const heading = document.createElement("h3");
      const titleLink = document.createElement("a");
      titleLink.href = "/tasks/" + encodeURIComponent(task.id) + ".md";
      titleLink.target = "_blank";
      titleLink.rel = "noopener";
      titleLink.textContent = task.title;
      heading.append(titleLink);
      const taskId = document.createElement("span");
      taskId.className = "task-id";
      taskId.textContent = task.id + " · " + task.priority;
      article.append(heading, taskId);

      const summary = document.createElement("p");
      summary.textContent = task.summary;
      article.append(summary);

      const meta = document.createElement("p");
      meta.className = "meta";
      meta.textContent = "Оновлено: " + task.updated;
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
      if (task.status === "done") {
        const archive = document.createElement("button");
        archive.type = "button";
        archive.className = "secondary";
        archive.textContent = "Архівувати";
        archive.setAttribute("aria-label", "Архівувати " + task.id);
        archive.dataset.focusKey = "archive:" + task.id;
        archive.disabled = refreshing || activeSaves.size > 0;
        archive.addEventListener("click", async () => {
          if (refreshing || activeSaves.size) return;
          const currentTask = tasks.get(task.id);
          if (!currentTask) return;
          activeSaves.add(task.id);
          refreshButton.disabled = true;
          renderTasks();
          showMessage("Архівування " + task.id + "…");
          try {
            await requestJson("/api/tasks/archive", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({ id: task.id, expectedRevision: currentTask.revision })
            });
            tasks.delete(task.id);
            pendingSelections.delete(task.id);
            showMessage(task.id + " переміщено до docs/archive/tasks.");
          } catch (error) {
            showMessage(error.message, true);
          } finally {
            activeSaves.delete(task.id);
            refreshButton.disabled = false;
            renderTasks();
          }
        });
        controls.append(archive);
      }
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
      for (const [status, label] of Object.entries(statusLabels)) {
        if (selectedStatus && status !== selectedStatus) continue;
        if (status === "done" && hideCompleted.checked) continue;
        const group = visible.filter((task) => task.status === status);
        if (!group.length && ["proposed", "local_accepted", "deferred"].includes(status)) continue;
        const column = document.createElement("section");
        column.className = "column";
        const heading = document.createElement("h2");
        const columnCount = document.createElement("span");
        columnCount.className = "column-count";
        columnCount.textContent = String(group.length);
        heading.append(label, columnCount);
        const list = document.createElement("div");
        list.className = "column-list";
        if (!group.length) {
          const empty = document.createElement("p");
          empty.className = "empty";
          empty.textContent = "Немає карток";
          list.append(empty);
        }
        for (const task of group) list.append(makeTaskCard(task));
        column.append(heading, list);
        taskList.append(column);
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
