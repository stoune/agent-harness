import { createServer } from "node:http";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { CanvasError, createCanvas, joinSession } from "@github/copilot-sdk/extension";
import declaration from "./extension.json" with { type: "json" };
import { renderPage } from "./page.mjs";
import { listTasks, TaskStoreError, updateTaskStatus } from "./tasks.mjs";

const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const servers = new Map();

function toCanvasError(error) {
    if (error instanceof TaskStoreError) {
        return new CanvasError(error.code.toLowerCase(), error.message);
    }
    return new CanvasError("storage_error", error instanceof Error ? error.message : String(error));
}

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

async function handleRequest(request, response) {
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
    if (request.method === "GET" && url.pathname === "/api/tasks") {
        respondJson(response, 200, await listTasks(workspaceRoot));
        return;
    }
    if (request.method === "POST" && url.pathname === "/api/tasks/status") {
        const input = await readJsonBody(request);
        const task = await updateTaskStatus(
            workspaceRoot,
            input?.id,
            input?.expectedStatus,
            input?.status,
        );
        respondJson(response, 200, task);
        return;
    }
    respondJson(response, 404, { error: "Not found." });
}

async function startServer() {
    let expectedHost;
    const server = createServer((request, response) => {
        if (request.headers.host !== expectedHost) {
            respondJson(response, 403, { error: "Host is not allowed." });
            return;
        }
        void handleRequest(request, response).catch((error) => {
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
    return { server, url: `http://127.0.0.1:${address.port}/` };
}

const actionHandlers = {
    set_task_status: async ({ input }) => {
        try {
            return await updateTaskStatus(
                workspaceRoot,
                input?.id,
                input?.expectedStatus,
                input?.status,
            );
        } catch (error) {
            throw toCanvasError(error);
        }
    },
};

await joinSession({
    canvases: declaration.canvases.map((canvas) => createCanvas({
        ...canvas,
        actions: canvas.actions?.map((action) => ({
            ...action,
            handler: actionHandlers[action.name],
        })),
        open: async ({ instanceId }) => {
            try {
                await listTasks(workspaceRoot);
                let entry = servers.get(instanceId);
                if (!entry) {
                    entry = await startServer();
                    servers.set(instanceId, entry);
                }
                return { title: canvas.displayName, url: entry.url };
            } catch (error) {
                throw toCanvasError(error);
            }
        },
        onClose: async ({ instanceId }) => {
            const entry = servers.get(instanceId);
            if (entry) {
                servers.delete(instanceId);
                await new Promise((resolveClose, rejectClose) => {
                    entry.server.close((error) => error ? rejectClose(error) : resolveClose());
                });
            }
        },
    })),
});
