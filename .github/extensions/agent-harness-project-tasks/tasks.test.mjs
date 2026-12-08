import assert from "node:assert/strict";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { renderPage } from "./page.mjs";
import { listTasks, TaskStoreError, updateTaskStatus } from "./tasks.mjs";

async function createWorkspace(t) {
    const root = await mkdtemp(join(tmpdir(), "agent-harness-task-canvas-"));
    const taskDirectory = join(root, "docs", "tasks");
    await mkdir(taskDirectory, { recursive: true });
    t.after(() => rm(root, { recursive: true, force: true }));
    return { root, taskDirectory };
}

function taskCard(status = "ready") {
    return `---
id: T-901
title: Example task
priority: P1
status: ${status}
depends_on: []
updated: 2026-12-03
summary: A task for testing.
---

# T-901: Example task

Keep this body unchanged.
`;
}

test("renders global status filters and hides completed tasks by default", () => {
    const page = renderPage();

    assert.match(page, /<select id="status-filter">/);
    assert.match(page, /<option value="">Усі статуси<\/option>/);
    assert.match(page, /<input id="hide-completed" type="checkbox" checked>/);
    assert.match(page, /task\.status === selectedStatus/);
    assert.match(page, /!hideCompleted\.checked \|\| task\.status !== "done"/);
    assert.match(page, /statusFilter\.addEventListener\("change", renderTasks\)/);
    assert.match(page, /hideCompleted\.addEventListener\("change", renderTasks\)/);
});

test("lists task cards and atomically updates only frontmatter status fields", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const path = join(taskDirectory, "T-901.md");
    await writeFile(path, taskCard(), "utf8");
    await writeFile(join(taskDirectory, "README.md"), "# ignored\n", "utf8");

    const tasks = await listTasks(root);
    assert.equal(tasks.length, 1);
    assert.equal(tasks[0].id, "T-901");

    const updated = await updateTaskStatus(root, "T-901", "ready", "in_progress");
    const saved = await readFile(path, "utf8");
    assert.equal(updated.status, "in_progress");
    assert.match(saved, /^status: in_progress$/m);
    assert.match(saved, /^updated: \d{4}-\d{2}-\d{2}$/m);
    assert.match(saved, /Keep this body unchanged\./);
});

test("preserves dollar replacement sequences in frontmatter", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const path = join(taskDirectory, "T-901.md");
    const original = taskCard()
        .replace("title: Example task", () => "title: 'Pay $$5 or $'' test $&'")
        .replace("summary: A task for testing.", () => "summary: 'x $$ and $& and $'' y'");
    await writeFile(path, original, "utf8");

    await updateTaskStatus(root, "T-901", "ready", "blocked");
    const [updated] = await listTasks(root);
    const saved = await readFile(path, "utf8");

    assert.equal(updated.title, "Pay $$5 or $' test $&");
    assert.equal(updated.summary, "x $$ and $& and $' y");
    assert.equal((saved.match(/Keep this body unchanged\./g) ?? []).length, 1);
});

test("rejects stale updates and invalid statuses", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    await writeFile(join(taskDirectory, "T-901.md"), taskCard("done"), "utf8");

    await assert.rejects(
        updateTaskStatus(root, "T-901", "ready", "blocked"),
        (error) => error instanceof TaskStoreError && error.code === "CONFLICT",
    );
    await assert.rejects(
        updateTaskStatus(root, "T-901", "done", "unknown"),
        (error) => error instanceof TaskStoreError && error.code === "INVALID_INPUT",
    );
    await assert.rejects(
        updateTaskStatus(root, "../outside", "ready", "done"),
        (error) => error instanceof TaskStoreError && error.code === "INVALID_INPUT",
    );
});

test("serializes simultaneous status changes and rejects a held cross-process lock", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const path = join(taskDirectory, "T-901.md");
    await writeFile(path, taskCard(), "utf8");

    const results = await Promise.allSettled([
        updateTaskStatus(root, "T-901", "ready", "blocked"),
        updateTaskStatus(root, "T-901", "ready", "done"),
    ]);
    assert.equal(results.filter((result) => result.status === "fulfilled").length, 1);
    const rejected = results.find((result) => result.status === "rejected");
    assert.equal(rejected.reason.code, "CONFLICT");

    const current = (await listTasks(root))[0];
    await writeFile(`${path}.lock`, "another process\n", "utf8");
    await assert.rejects(
        updateTaskStatus(root, "T-901", current.status, "ready"),
        (error) => error instanceof TaskStoreError && error.code === "CONFLICT",
    );
});

test("rejects a stale revision even when the status did not change", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const path = join(taskDirectory, "T-901.md");
    await writeFile(path, taskCard(), "utf8");
    const [original] = await listTasks(root);
    await writeFile(path, taskCard().replace("Keep this body unchanged.", "Edited elsewhere."), "utf8");

    await assert.rejects(
        updateTaskStatus(root, original.id, original.status, "blocked", original.revision),
        (error) => error instanceof TaskStoreError && error.code === "CONFLICT",
    );
    assert.match(await readFile(path, "utf8"), /Edited elsewhere\./);

    const [current] = await listTasks(root);
    const saved = await updateTaskStatus(root, current.id, current.status, "blocked", current.revision);
    assert.notEqual(saved.revision, current.revision);
    assert.equal(saved.revision, (await listTasks(root))[0].revision);
});
