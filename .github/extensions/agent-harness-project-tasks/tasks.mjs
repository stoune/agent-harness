import { createHash, randomUUID } from "node:crypto";
import fsPromises from "node:fs/promises";
import { mkdir, open, readFile, readdir, rename, unlink, writeFile } from "node:fs/promises";
import { basename, dirname, join } from "node:path";

export const TASK_STATUSES = [
    "proposed",
    "ready",
    "in_progress",
    "blocked",
    "local_accepted",
    "done",
    "deferred",
];

const taskIdPattern = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
const statusSet = new Set(TASK_STATUSES);
const updateQueues = new Map();

function revisionOf(text) {
    return createHash("sha256").update(text, "utf8").digest("hex");
}

export class TaskStoreError extends Error {
    constructor(code, message, httpStatus = 400) {
        super(message);
        this.name = "TaskStoreError";
        this.code = code;
        this.httpStatus = httpStatus;
    }
}

function decodeScalar(value, source, field) {
    const trimmed = value.trim();
    if (trimmed.startsWith('"')) {
        try {
            const decoded = JSON.parse(trimmed);
            if (typeof decoded === "string") {
                return decoded;
            }
        } catch {
            throw new TaskStoreError("INVALID_CARD", `${source}: invalid quoted ${field}.`, 500);
        }
        throw new TaskStoreError("INVALID_CARD", `${source}: ${field} must be a string.`, 500);
    }
    if (trimmed.startsWith("'")) {
        if (!trimmed.endsWith("'")) {
            throw new TaskStoreError("INVALID_CARD", `${source}: invalid quoted ${field}.`, 500);
        }
        return trimmed.slice(1, -1).replaceAll("''", "'");
    }
    return trimmed;
}

function parseCard(text, source) {
    const normalized = text.replace(/\r\n/g, "\n");
    const match = normalized.match(/^---\n([\s\S]*?)\n---(?:\n|$)/);
    if (!match) {
        throw new TaskStoreError("INVALID_CARD", `${source}: task frontmatter is missing or malformed.`, 500);
    }

    const fields = new Map();
    for (const line of match[1].split("\n")) {
        if (!line.trim() || line.trimStart().startsWith("#")) {
            continue;
        }
        const fieldMatch = line.match(/^([A-Za-z0-9_-]+):\s*(.*)$/);
        if (!fieldMatch) {
            throw new TaskStoreError("INVALID_CARD", `${source}: invalid frontmatter line.`, 500);
        }
        const [, key, value] = fieldMatch;
        if (fields.has(key)) {
            throw new TaskStoreError("INVALID_CARD", `${source}: duplicate frontmatter field ${key}.`, 500);
        }
        fields.set(key, value);
    }

    const card = {};
    for (const field of ["id", "title", "priority", "status", "updated", "summary"]) {
        if (!fields.has(field)) {
            throw new TaskStoreError("INVALID_CARD", `${source}: missing required field ${field}.`, 500);
        }
        card[field] = decodeScalar(fields.get(field), source, field);
        if (!card[field]) {
            throw new TaskStoreError("INVALID_CARD", `${source}: empty required field ${field}.`, 500);
        }
    }
    if (!taskIdPattern.test(card.id) || basename(source, ".md") !== card.id) {
        throw new TaskStoreError("INVALID_CARD", `${source}: task ID must match its filename.`, 500);
    }
    if (!statusSet.has(card.status)) {
        throw new TaskStoreError("INVALID_CARD", `${source}: unsupported status ${card.status}.`, 500);
    }

    const rawDependencies = fields.get("depends_on")?.trim() ?? "[]";
    if (!rawDependencies.startsWith("[") || !rawDependencies.endsWith("]")) {
        throw new TaskStoreError("INVALID_CARD", `${source}: depends_on must be an inline list.`, 500);
    }
    const dependencies = rawDependencies.slice(1, -1).trim();
    card.dependsOn = dependencies
        ? dependencies.split(",").map((item) => decodeScalar(item, source, "depends_on"))
        : [];
    return card;
}

function taskDirectory(workspaceRoot) {
    return join(workspaceRoot, "docs", "tasks");
}

export async function listTasks(workspaceRoot) {
    const directory = taskDirectory(workspaceRoot);
    let entries;
    try {
        entries = await readdir(directory, { withFileTypes: true });
    } catch (error) {
        throw new TaskStoreError(
            "STORAGE_ERROR",
            `Cannot read task directory ${directory}: ${error.message}`,
            500,
        );
    }

    const files = entries
        .filter((entry) => entry.isFile() && /\.md$/i.test(entry.name) && entry.name.toLowerCase() !== "readme.md")
        .map((entry) => entry.name)
        .sort();
    const tasks = [];
    const seenIds = new Set();
    for (const file of files) {
        const source = join(directory, file);
        let text;
        try {
            text = await readFile(source, "utf8");
        } catch (error) {
            throw new TaskStoreError("STORAGE_ERROR", `Cannot read ${source}: ${error.message}`, 500);
        }
        const task = parseCard(text, source);
        if (seenIds.has(task.id)) {
            throw new TaskStoreError("INVALID_CARD", `Duplicate task ID ${task.id}.`, 500);
        }
        seenIds.add(task.id);
        tasks.push({ ...task, revision: revisionOf(text) });
    }
    return tasks;
}

function validateStatusInput(id, expectedStatus, status) {
    if (typeof id !== "string" || !taskIdPattern.test(id)) {
        throw new TaskStoreError("INVALID_INPUT", "Task ID is invalid.", 400);
    }
    if (typeof expectedStatus !== "string" || !statusSet.has(expectedStatus)) {
        throw new TaskStoreError("INVALID_INPUT", "Expected status is invalid.", 400);
    }
    if (typeof status !== "string" || !statusSet.has(status)) {
        throw new TaskStoreError("INVALID_INPUT", "New status is invalid.", 400);
    }
}

function replaceCardStatus(text, source, status, updated) {
    const normalized = text.replace(/\r\n/g, "\n");
    const match = normalized.match(/^---\n([\s\S]*?)\n---(?=\n|$)/);
    if (!match) {
        throw new TaskStoreError("INVALID_CARD", `${source}: task frontmatter is missing or malformed.`, 500);
    }

    let statusCount = 0;
    let updatedCount = 0;
    const lines = match[1].split("\n").map((line) => {
        if (/^status:\s*/.test(line)) {
            statusCount += 1;
            return `status: ${status}`;
        }
        if (/^updated:\s*/.test(line)) {
            updatedCount += 1;
            return `updated: ${updated}`;
        }
        return line;
    });
    if (statusCount !== 1 || updatedCount !== 1) {
        throw new TaskStoreError("INVALID_CARD", `${source}: expected one status and updated field.`, 500);
    }
    const replacement = `---\n${lines.join("\n")}\n---`;
    return normalized.slice(0, match.index)
        + replacement
        + normalized.slice(match.index + match[0].length);
}

async function writeAtomically(path, text, expectedText) {
    const temporaryPath = join(
        dirname(path),
        `.${basename(path)}.${process.pid}.${randomUUID()}.tmp`,
    );
    let failure;
    try {
        await writeFile(temporaryPath, text, { encoding: "utf8", flag: "wx" });
        const currentText = await readFile(path, "utf8");
        if (currentText !== expectedText) {
            throw new TaskStoreError(
                "CONFLICT",
                `Task file ${path} changed during the update; refresh and retry.`,
                409,
            );
        }
        await rename(temporaryPath, path);
    } catch (error) {
        failure = error;
    }

    try {
        await unlink(temporaryPath);
    } catch (cleanupError) {
        if (cleanupError.code !== "ENOENT") {
            throw new TaskStoreError(
                "STORAGE_ERROR",
                `Cannot update ${path}: ${failure?.message ?? "write succeeded"}; temporary cleanup failed: ${cleanupError.message}`,
                500,
            );
        }
    }
    if (failure instanceof TaskStoreError) {
        throw failure;
    }
    if (failure) {
        throw new TaskStoreError("STORAGE_ERROR", `Cannot update ${path}: ${failure.message}`, 500);
    }
}

async function withFileLock(source, operation) {
    const lockPath = `${source}.lock`;
    let handle;
    try {
        handle = await open(lockPath, "wx");
        await handle.writeFile(`${process.pid}\n`, "utf8");
    } catch (error) {
        if (handle) {
            await handle.close();
            try {
                await unlink(lockPath);
            } catch (cleanupError) {
                if (cleanupError.code !== "ENOENT") {
                    throw new TaskStoreError(
                        "STORAGE_ERROR",
                        `Cannot create task lock: ${error.message}; cleanup failed: ${cleanupError.message}`,
                        500,
                    );
                }
            }
        }
        if (error.code === "EEXIST") {
            throw new TaskStoreError(
                "CONFLICT",
                `Task ${basename(source, ".md")} is locked by another session or an interrupted update. Retry shortly; if no update is active, remove ${lockPath} and try again.`,
                409,
            );
        }
        throw new TaskStoreError("STORAGE_ERROR", `Cannot lock ${source}: ${error.message}`, 500);
    }

    let result;
    let operationFailure;
    try {
        result = await operation();
    } catch (error) {
        operationFailure = error;
    }

    let cleanupFailure;
    try {
        await handle.close();
    } catch (error) {
        cleanupFailure = error;
    }
    try {
        await unlink(lockPath);
    } catch (error) {
        if (error.code !== "ENOENT") {
            cleanupFailure ??= error;
        }
    }
    if (cleanupFailure) {
        throw new TaskStoreError(
            "STORAGE_ERROR",
            `Cannot release task lock ${lockPath}: ${cleanupFailure.message}${operationFailure ? `; update failed: ${operationFailure.message}` : ""}`,
            500,
        );
    }
    if (operationFailure) {
        throw operationFailure;
    }
    return result;
}

function serializeUpdate(source, operation) {
    const previous = updateQueues.get(source) ?? Promise.resolve();
    const current = previous.then(operation, operation);
    updateQueues.set(source, current);
    return current.finally(() => {
        if (updateQueues.get(source) === current) {
            updateQueues.delete(source);
        }
    });
}

export async function archiveTask(workspaceRoot, id, expectedRevision) {
    if (typeof id !== "string" || !taskIdPattern.test(id)) {
        throw new TaskStoreError("INVALID_INPUT", "Task ID is invalid.", 400);
    }
    if (typeof expectedRevision !== "string" || !/^[a-f0-9]{64}$/.test(expectedRevision)) {
        throw new TaskStoreError("INVALID_INPUT", "Expected revision is invalid.", 400);
    }
    const source = join(taskDirectory(workspaceRoot), `${id}.md`);
    const archiveDirectory = join(workspaceRoot, "docs", "archive", "tasks");
    const target = join(archiveDirectory, `${id}.md`);
    return serializeUpdate(source, () => withFileLock(source, async () => {
        let text;
        try {
            text = await readFile(source, "utf8");
        } catch (error) {
            if (error.code === "ENOENT") {
                throw new TaskStoreError("NOT_FOUND", `Task ${id} was not found.`, 404);
            }
            throw new TaskStoreError("STORAGE_ERROR", `Cannot read ${source}: ${error.message}`, 500);
        }
        const current = parseCard(text, source);
        if (revisionOf(text) !== expectedRevision) {
            throw new TaskStoreError("CONFLICT", `Task ${id} changed since it was loaded; refresh and retry.`, 409);
        }
        if (current.status !== "done") {
            throw new TaskStoreError("INVALID_INPUT", "Only done tasks can be archived.", 400);
        }

        const temporaryPath = join(
            archiveDirectory,
            `.${id}.${process.pid}.${randomUUID()}.tmp`,
        );
        let handle;
        let stage = "temporary archive";
        try {
            await mkdir(archiveDirectory, { recursive: true });
            handle = await fsPromises.open(temporaryPath, "wx");
            await handle.writeFile(text, "utf8");
            await handle.sync();
            await handle.close();
            handle = undefined;

            stage = "archive publication";
            try {
                await fsPromises.link(temporaryPath, target);
            } catch (error) {
                if (error.code !== "EEXIST") {
                    throw error;
                }
                let existingText;
                try {
                    existingText = await fsPromises.readFile(target, "utf8");
                } catch (readError) {
                    throw new TaskStoreError(
                        "STORAGE_ERROR",
                        `Cannot verify existing archive ${target}: ${readError.message}`,
                        500,
                    );
                }
                if (existingText !== text) {
                    throw new TaskStoreError(
                        "CONFLICT",
                        `Archive already contains ${id}.md with different contents.`,
                        409,
                    );
                }
            }
        } catch (error) {
            const cleanupErrors = [];
            if (handle) {
                try {
                    await handle.close();
                } catch (cleanupError) {
                    cleanupErrors.push(`temporary file close failed: ${cleanupError.message}`);
                }
            }
            try {
                await fsPromises.unlink(temporaryPath);
            } catch (cleanupError) {
                if (cleanupError.code !== "ENOENT") {
                    cleanupErrors.push(`temporary file cleanup failed: ${cleanupError.message}`);
                }
            }
            const cleanupMessage = cleanupErrors.length ? `; ${cleanupErrors.join("; ")}` : "";
            if (error instanceof TaskStoreError) {
                throw new TaskStoreError(
                    error.code,
                    `${error.message}${cleanupMessage}`,
                    error.httpStatus,
                );
            }
            throw new TaskStoreError(
                "STORAGE_ERROR",
                `Cannot create ${stage} for ${target}: ${error.message}${cleanupMessage}`,
                500,
            );
        }
        try {
            await fsPromises.unlink(source);
        } catch (error) {
            if (error.code !== "ENOENT") {
                let temporaryCleanupMessage = "";
                try {
                    await fsPromises.unlink(temporaryPath);
                } catch (cleanupError) {
                    if (cleanupError.code !== "ENOENT") {
                        temporaryCleanupMessage = `; temporary file cleanup failed for ${temporaryPath}: ${cleanupError.message}`;
                    }
                }
                throw new TaskStoreError(
                    "STORAGE_ERROR",
                    `Cannot remove original task ${source}: ${error.message}; complete archive retained at ${target}${temporaryCleanupMessage}`,
                    500,
                );
            }
        }
        try {
            await fsPromises.unlink(temporaryPath);
        } catch (error) {
            if (error.code !== "ENOENT") {
                throw new TaskStoreError(
                    "STORAGE_ERROR",
                    `Task ${id} was archived, but temporary file cleanup failed for ${temporaryPath}: ${error.message}`,
                    500,
                );
            }
        }
        return { id, archived: true };
    }));
}

export async function updateTaskStatus(workspaceRoot, id, expectedStatus, status, expectedRevision) {
    validateStatusInput(id, expectedStatus, status);
    if (expectedRevision !== undefined
        && (typeof expectedRevision !== "string" || !/^[a-f0-9]{64}$/.test(expectedRevision))) {
        throw new TaskStoreError("INVALID_INPUT", "Expected revision is invalid.", 400);
    }
    const source = join(taskDirectory(workspaceRoot), `${id}.md`);
    return serializeUpdate(source, () => withFileLock(source, async () => {
        let text;
        try {
            text = await readFile(source, "utf8");
        } catch (error) {
            if (error.code === "ENOENT") {
                throw new TaskStoreError("NOT_FOUND", `Task ${id} was not found.`, 404);
            }
            throw new TaskStoreError("STORAGE_ERROR", `Cannot read ${source}: ${error.message}`, 500);
        }

        const current = parseCard(text, source);
        if (current.id !== id) {
            throw new TaskStoreError("NOT_FOUND", `Task ${id} was not found.`, 404);
        }
        const revision = revisionOf(text);
        if (current.status !== expectedStatus || (expectedRevision !== undefined && expectedRevision !== revision)) {
            throw new TaskStoreError(
                "CONFLICT",
                `Task ${id} changed since it was loaded; refresh and retry.`,
                409,
            );
        }
        if (current.status === status) {
            return { ...current, revision };
        }

        const updated = new Date().toISOString().slice(0, 10);
        const newText = replaceCardStatus(text, source, status, updated);
        await writeAtomically(source, newText, text);
        return { ...current, status, updated, revision: revisionOf(newText) };
    }));
}
