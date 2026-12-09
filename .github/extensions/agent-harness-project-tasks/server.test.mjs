import assert from "node:assert/strict";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { startTaskServer } from "./server.mjs";

test("local HTTP board rejects stale revisions and untrusted origins", async (t) => {
    const root = await mkdtemp(join(tmpdir(), "task-board-http-"));
    t.after(() => rm(root, { recursive: true, force: true }));
    const directory = join(root, "docs", "tasks");
    await mkdir(directory, { recursive: true });
    const path = join(directory, "T-901.md");
    const card = `---
id: T-901
title: Example
priority: P1
status: ready
depends_on: []
updated: 2026-12-03
summary: Example task.
---

Original body.
`;
    await writeFile(path, card, "utf8");
    const { server, url } = await startTaskServer(root);
    t.after(() => new Promise((resolve, reject) => server.close((error) => error ? reject(error) : resolve())));

    const response = await fetch(new URL("api/tasks", url));
    assert.equal(response.status, 200);
    const [task] = await response.json();
    const payload = { id: task.id, expectedStatus: task.status, status: "done", expectedRevision: task.revision };
    const post = (body, origin) => fetch(new URL("api/tasks/status", url), {
        method: "POST",
        headers: { "Content-Type": "application/json", ...(origin ? { Origin: origin } : {}) },
        body: JSON.stringify(body),
    });

    assert.equal((await post(payload, "https://example.invalid")).status, 403);
    assert.equal((await post({ ...payload, expectedRevision: undefined })).status, 400);
    await writeFile(path, card.replace("Original body.", "External edit."), "utf8");
    const conflict = await post(payload, new URL(url).origin);
    assert.equal(conflict.status, 409);
    assert.match((await conflict.json()).error, /refresh and retry/);
    assert.match(await readFile(path, "utf8"), /External edit\./);

    const [fresh] = await (await fetch(new URL("api/tasks", url))).json();
    const success = await post({ ...payload, expectedRevision: fresh.revision });
    assert.equal(success.status, 200);
    assert.equal((await success.json()).status, "done");
    assert.match(await readFile(path, "utf8"), /External edit\./);

    await writeFile(path, "invalid card\n", "utf8");
    const invalid = await fetch(new URL("api/tasks", url));
    assert.equal(invalid.status, 500);

});

test("archive endpoint moves only done tasks with a fresh revision", async (t) => {
    const root = await mkdtemp(join(tmpdir(), "task-board-archive-"));
    t.after(() => rm(root, { recursive: true, force: true }));
    const directory = join(root, "docs", "tasks");
    await mkdir(directory, { recursive: true });
    const card = (id, status) => `---
id: ${id}
title: Example
priority: P1
status: ${status}
depends_on: []
updated: 2026-12-03
summary: Example task.
---
`;
    await writeFile(join(directory, "T-910.md"), card("T-910", "ready"), "utf8");
    await writeFile(join(directory, "T-911.md"), card("T-911", "done"), "utf8");
    const { server, url } = await startTaskServer(root);
    t.after(() => new Promise((resolve, reject) => server.close((error) => error ? reject(error) : resolve())));
    const tasks = await (await fetch(new URL("api/tasks", url))).json();
    const post = (body) => fetch(new URL("api/tasks/archive", url), {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
    });
    const raw = await fetch(new URL("tasks/T-910.md", url));
    assert.equal(raw.status, 200);
    assert.match(await raw.text(), /id: T-910/);
    assert.equal((await fetch(new URL("tasks/missing.md", url))).status, 404);
    assert.equal((await fetch(new URL("tasks/..%2Fx.md", url))).status, 400);
    const ready = tasks.find((task) => task.id === "T-910");
    const done = tasks.find((task) => task.id === "T-911");

    assert.equal((await post({ id: ready.id, expectedRevision: ready.revision })).status, 400);
    assert.equal((await post({ id: done.id, expectedRevision: "0".repeat(64) })).status, 409);
    assert.equal((await post({ id: done.id, expectedRevision: done.revision })).status, 200);
    assert.match(await readFile(join(root, "docs", "archive", "tasks", "T-911.md"), "utf8"), /id: T-911/);
    const remaining = await (await fetch(new URL("api/tasks", url))).json();
    assert.deepEqual(remaining.map((task) => task.id), ["T-910"]);
});
