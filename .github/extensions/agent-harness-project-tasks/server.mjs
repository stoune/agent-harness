import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { archiveTask, listTasks, TaskStoreError, updateTaskStatus } from "./tasks.mjs";
import { renderPage } from "./page.mjs";

function respondJson(response, status, value) {
    response.writeHead(status, {
        "Content-Type": "application/json; charset=utf-8",
        "Cache-Control": "no-store",
        "X-Content-Type-Options": "nosniff",
    });
    response.end(JSON.stringify(value));
}

async function readJsonBody(request) {
    if (!request.headers["content-type"]?.toLowerCase().startsWith("application/json")) {
        throw new TaskStoreError("INVALID_INPUT", "Content-Type must be application/json.", 400);
    }

    let body = "";
    for await (const chunk of request) {
        body += chunk;
        if (Buffer.byteLength(body, "utf8") > 8192) {
            throw new TaskStoreError("INVALID_INPUT", "Request body is too large.", 413);
        }
    }
    try {
        return JSON.parse(body);
    } catch {
        throw new TaskStoreError("INVALID_INPUT", "Request body must be valid JSON.", 400);
    }
}

async function handleRequest(request, response, workspaceRoot) {
    const url = new URL(request.url ?? "/", "http://127.0.0.1");
    if (request.method === "GET" && url.pathname === "/") {
        response.writeHead(200, {
            "Content-Type": "text/html; charset=utf-8",
            "Cache-Control": "no-store",
            "Content-Security-Policy": "default-src 'self'; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; connect-src 'self'; base-uri 'none'; form-action 'self'",
            "X-Content-Type-Options": "nosniff",
            "Referrer-Policy": "no-referrer",
        });
        response.end(renderPage());
        return;
    }
    if (request.method === "GET" && /^\/tasks\/[^/]+\.md$/.test(url.pathname)) {
        const id = decodeURIComponent(url.pathname.slice("/tasks/".length, -".md".length));
        if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/.test(id)) {
            throw new TaskStoreError("INVALID_INPUT", "Task ID is invalid.", 400);
        }
        let text;
        try {
            text = await readFile(join(workspaceRoot, "docs", "tasks", `${id}.md`), "utf8");
        } catch (error) {
            if (error.code === "ENOENT") {
                throw new TaskStoreError("NOT_FOUND", `Task ${id} was not found.`, 404);
            }
            throw error;
        }
        response.writeHead(200, {
            "Content-Type": "text/markdown; charset=utf-8",
            "Cache-Control": "no-store",
            "X-Content-Type-Options": "nosniff",
        });
        response.end(text);
        return;
    }
    if (request.method === "GET" && url.pathname === "/api/tasks") {
        respondJson(response, 200, await listTasks(workspaceRoot));
        return;
    }
    if (request.method === "POST" && url.pathname === "/api/tasks/status") {
        const input = await readJsonBody(request);
        if (typeof input?.expectedRevision !== "string") {
            throw new TaskStoreError("INVALID_INPUT", "Expected revision is required.", 400);
        }
        const task = await updateTaskStatus(
            workspaceRoot, input?.id, input?.expectedStatus, input?.status, input.expectedRevision,
        );
        respondJson(response, 200, task);
        return;
    }
    if (request.method === "POST" && url.pathname === "/api/tasks/archive") {
        const input = await readJsonBody(request);
        respondJson(response, 200, await archiveTask(workspaceRoot, input?.id, input?.expectedRevision));
        return;
    }
    respondJson(response, 404, { error: "Not found." });
}

export async function startTaskServer(workspaceRoot) {
    let expectedHost;
    const server = createServer((request, response) => {
        if (request.headers.host !== expectedHost
            || (request.headers.origin && request.headers.origin !== `http://${expectedHost}`)) {
            respondJson(response, 403, { error: "Host or origin is not allowed." });
            return;
        }
        void handleRequest(request, response, workspaceRoot).catch((error) => {
            if (response.headersSent) {
                response.destroy(error instanceof Error ? error : undefined);
                return;
            }
            const status = error instanceof TaskStoreError ? error.httpStatus : 500;
            respondJson(response, status, {
                error: error instanceof Error ? error.message : String(error),
            });
        });
    });
    await new Promise((resolveListen, rejectListen) => {
        server.once("error", rejectListen);
        server.listen(0, "127.0.0.1", () => {
            server.off("error", rejectListen);
            resolveListen();
        });
    });

    const address = server.address();
    if (!address || typeof address === "string") {
        await new Promise((resolveClose, rejectClose) => {
            server.close((error) => error ? rejectClose(error) : resolveClose());
        });
        throw new Error("The task canvas server did not receive a TCP address.");
    }
    expectedHost = `127.0.0.1:${address.port}`;
    return { server, url: `http://${expectedHost}/` };
}
