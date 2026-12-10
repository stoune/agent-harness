import assert from "node:assert/strict";
import fsPromises from "node:fs/promises";
import { mkdtemp, mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { renderPage } from "./page.mjs";
import { archiveTask, listTasks, TaskStoreError, updateTaskStatus } from "./tasks.mjs";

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

test("archive write failure after a partial temporary write preserves the source and publishes no archive", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const source = join(taskDirectory, "T-901.md");
    const original = taskCard("done");
    await writeFile(source, original, "utf8");
    const [task] = await listTasks(root);
    const archiveDirectory = join(root, "docs", "archive", "tasks");
    const originalOpen = fsPromises.open;

    fsPromises.open = async (path, ...args) => {
        const handle = await originalOpen(path, ...args);
        if (!String(path).endsWith(".tmp")) {
            return handle;
        }
        return {
            writeFile: async (contents, ...writeArgs) => {
                await handle.writeFile(contents.slice(0, Math.ceil(contents.length / 2)), ...writeArgs);
                const error = new Error("injected partial write failure");
                error.code = "EIO";
                throw error;
            },
            sync: () => handle.sync(),
            close: () => handle.close(),
        };
    };
    t.after(() => {
        fsPromises.open = originalOpen;
    });

    await assert.rejects(
        archiveTask(root, task.id, task.revision),
        (error) => error instanceof TaskStoreError
            && error.code === "STORAGE_ERROR"
            && /injected partial write failure/.test(error.message),
    );
    assert.equal(await readFile(source, "utf8"), original);
    await assert.rejects(readFile(join(archiveDirectory, "T-901.md")), { code: "ENOENT" });
    assert.deepEqual(await readdir(archiveDirectory), []);
});

test("archive refuses an occupied destination without replacing it or removing the source", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const source = join(taskDirectory, "T-901.md");
    const original = taskCard("done");
    const archived = "existing archive content\n";
    await writeFile(source, original, "utf8");
    const [task] = await listTasks(root);
    const archiveDirectory = join(root, "docs", "archive", "tasks");
    await mkdir(archiveDirectory, { recursive: true });
    const target = join(archiveDirectory, "T-901.md");
    await writeFile(target, archived, "utf8");

    await assert.rejects(
        archiveTask(root, task.id, task.revision),
        (error) => error instanceof TaskStoreError && error.code === "CONFLICT",
    );
    assert.equal(await readFile(source, "utf8"), original);
    assert.equal(await readFile(target, "utf8"), archived);
    assert.deepEqual(await readdir(archiveDirectory), ["T-901.md"]);
});

test("archive reports an error when it cannot read an existing destination", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const source = join(taskDirectory, "T-901.md");
    const original = taskCard("done");
    const archived = "existing archive content\n";
    await writeFile(source, original, "utf8");
    const [task] = await listTasks(root);
    const archiveDirectory = join(root, "docs", "archive", "tasks");
    await mkdir(archiveDirectory, { recursive: true });
    const target = join(archiveDirectory, "T-901.md");
    await writeFile(target, archived, "utf8");
    const originalReadFile = fsPromises.readFile;
    fsPromises.readFile = async (path, ...args) => {
        if (String(path) === target) {
            const error = new Error("injected archive read failure");
            error.code = "EACCES";
            throw error;
        }
        return originalReadFile(path, ...args);
    };
    t.after(() => {
        fsPromises.readFile = originalReadFile;
    });

    await assert.rejects(
        archiveTask(root, task.id, task.revision),
        (error) => error instanceof TaskStoreError
            && error.code === "STORAGE_ERROR"
            && /Cannot verify existing archive/.test(error.message),
    );
    assert.equal(await readFile(source, "utf8"), original);
    assert.equal(await readFile(target, "utf8"), archived);
    assert.deepEqual(await readdir(archiveDirectory), ["T-901.md"]);
});

test("archive publication does not overwrite a destination created concurrently", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const source = join(taskDirectory, "T-901.md");
    const original = taskCard("done");
    const competingContent = "created by a competing archive operation\n";
    await writeFile(source, original, "utf8");
    const [task] = await listTasks(root);
    const archiveDirectory = join(root, "docs", "archive", "tasks");
    const target = join(archiveDirectory, "T-901.md");
    const originalLink = fsPromises.link;
    fsPromises.link = async (temporaryPath, targetPath) => {
        await writeFile(targetPath, competingContent, "utf8");
        return originalLink(temporaryPath, targetPath);
    };
    t.after(() => {
        fsPromises.link = originalLink;
    });

    await assert.rejects(
        archiveTask(root, task.id, task.revision),
        (error) => error instanceof TaskStoreError && error.code === "CONFLICT",
    );
    assert.equal(await readFile(source, "utf8"), original);
    assert.equal(await readFile(target, "utf8"), competingContent);
    assert.deepEqual(await readdir(archiveDirectory), ["T-901.md"]);
});

test("archive retry succeeds after original removal failed once", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const source = join(taskDirectory, "T-901.md");
    const original = taskCard("done");
    await writeFile(source, original, "utf8");
    const [task] = await listTasks(root);
    const target = join(root, "docs", "archive", "tasks", "T-901.md");
    const originalUnlink = fsPromises.unlink;
    let failSourceRemoval = true;
    fsPromises.unlink = async (path, ...args) => {
        if (String(path) === source && failSourceRemoval) {
            failSourceRemoval = false;
            const error = new Error("injected source removal failure");
            error.code = "EPERM";
            throw error;
        }
        return originalUnlink(path, ...args);
    };
    t.after(() => {
        fsPromises.unlink = originalUnlink;
    });

    await assert.rejects(
        archiveTask(root, task.id, task.revision),
        (error) => error instanceof TaskStoreError
            && error.code === "STORAGE_ERROR"
            && /complete archive retained/.test(error.message),
    );
    assert.equal(await readFile(source, "utf8"), original);
    assert.equal(await readFile(target, "utf8"), original);

    assert.deepEqual(await archiveTask(root, task.id, task.revision), { id: task.id, archived: true });
    await assert.rejects(readFile(source), { code: "ENOENT" });
    assert.equal(await readFile(target, "utf8"), original);
    assert.deepEqual(await readdir(join(root, "docs", "archive", "tasks")), ["T-901.md"]);
});

test("archive succeeds if the source disappears after publishing the complete copy", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const source = join(taskDirectory, "T-901.md");
    const original = taskCard("done");
    await writeFile(source, original, "utf8");
    const [task] = await listTasks(root);
    const target = join(root, "docs", "archive", "tasks", "T-901.md");
    const originalUnlink = fsPromises.unlink;
    fsPromises.unlink = async (path, ...args) => {
        if (String(path) === source) {
            await originalUnlink(path, ...args);
            const error = new Error("source was removed concurrently");
            error.code = "ENOENT";
            throw error;
        }
        return originalUnlink(path, ...args);
    };
    t.after(() => {
        fsPromises.unlink = originalUnlink;
    });

    assert.deepEqual(await archiveTask(root, task.id, task.revision), { id: task.id, archived: true });
    await assert.rejects(readFile(source), { code: "ENOENT" });
    assert.equal(await readFile(target, "utf8"), original);
    assert.deepEqual(await readdir(join(root, "docs", "archive", "tasks")), ["T-901.md"]);
});

test("archive reports temporary cleanup failures alongside the write failure", async (t) => {
    const { root, taskDirectory } = await createWorkspace(t);
    const source = join(taskDirectory, "T-901.md");
    const original = taskCard("done");
    await writeFile(source, original, "utf8");
    const [task] = await listTasks(root);
    const originalOpen = fsPromises.open;
    const originalUnlink = fsPromises.unlink;

    fsPromises.open = async (path, ...args) => {
        const handle = await originalOpen(path, ...args);
        if (!String(path).endsWith(".tmp")) {
            return handle;
        }
        return {
            writeFile: async () => {
                const error = new Error("injected write failure");
                error.code = "EIO";
                throw error;
            },
            sync: () => handle.sync(),
            close: () => handle.close(),
        };
    };
    fsPromises.unlink = async (path, ...args) => {
        if (String(path).endsWith(".tmp")) {
            const error = new Error("injected cleanup failure");
            error.code = "EPERM";
            throw error;
        }
        return originalUnlink(path, ...args);
    };
    t.after(async () => {
        fsPromises.open = originalOpen;
        fsPromises.unlink = originalUnlink;
    });

    await assert.rejects(
        archiveTask(root, task.id, task.revision),
        (error) => error instanceof TaskStoreError
            && error.code === "STORAGE_ERROR"
            && /injected write failure/.test(error.message)
            && /temporary file cleanup failed: injected cleanup failure/.test(error.message),
    );
    assert.equal(await readFile(source, "utf8"), original);
    assert.equal((await readdir(join(root, "docs", "archive", "tasks"))).length, 1);
});
