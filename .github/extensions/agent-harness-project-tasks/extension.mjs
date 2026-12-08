import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { CanvasError, createCanvas, joinSession } from "@github/copilot-sdk/extension";
import declaration from "./extension.json" with { type: "json" };
import { listTasks, TaskStoreError, updateTaskStatus } from "./tasks.mjs";
import { startTaskServer } from "./server.mjs";

const workspaceRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const servers = new Map();

function toCanvasError(error) {
    if (error instanceof TaskStoreError) {
        return new CanvasError(error.code.toLowerCase(), error.message);
    }
    return new CanvasError("storage_error", error instanceof Error ? error.message : String(error));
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
                    entry = await startTaskServer(workspaceRoot);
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
