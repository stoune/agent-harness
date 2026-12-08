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
    assert.match((await invalid.json()).error, /frontmatter/);
});
