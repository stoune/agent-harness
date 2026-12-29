# Task cards and Git-ref claims

Current `agent-ctl` implementation. User commands are in the [reference](./reference.md#agent-ctl-plan-examples).

## Level 1. What you need to use it

A task is described in a normal Markdown file. A **claim** is a temporary “someone is working on this task” marker, not a change to the card itself. It helps avoid parallel work on the same task: linked worktrees of one Git clone share claims. Claims are useful even in a single agent session: they remain visible in `status`, making it easier to remember which tasks are in progress after switching tasks or returning to work. Separate Git clones do not share claims.

To start, inspect `agent-ctl plan status` and claim the task you want. Before a manual `claim`, check that the task is actually ready. Release it when finished. A claim does **not lock** files or replace verification of the result.

If you see a conflict, first check the status and owner again. Do not use `--force` automatically. Step-by-step commands and recovery guidance are in the [reference](./reference.md#agent-ctl-plan-examples).

## Level 2. Data and workflow

The goal is to keep persistent task state in files and temporary agent activity separate, without a shared JSON file that concurrent agents could overwrite. Git refs store **claims**, not the Markdown task cards themselves. A *worktree* is a separate working directory linked to the same Git clone. TTL (*time to live*) is how long a claim remains active.

### Data locations

```mermaid
flowchart LR
    Cards["Markdown task cards<br/>persistent status and dependencies"]
    Index["Roadmap<br/>derived table"]
    CLI["agent-ctl plan"]
    Ref["Claim Git refs<br/>shared by worktrees of one clone"]
    Blob["Git blobs<br/>temporary claim data"]
    Cards --> CLI
    CLI -->|sync| Index
    CLI <-->|claim, progress, release| Ref
    Ref --> Blob
    CLI -->|status| View["Combined status"]
```

| Data | Location | Role |
|---|---|---|
| ID, title, priority, persistent status, dependencies | Markdown card in a configured tasks directory. | Versioned task description and source of persistent state. |
| Task table | Generated portion of a roadmap index. | Derived card overview, not a separate claim state. |
| Owner, agent name, live status, expiry, note, checks | Blob referenced by a task-specific ref. | Temporary activity; does not replace the card. |

`agent-ctl plan status` reads cards and refs. An active claim supplies the displayed `liveStatus`; otherwise the card status is shown. An expired ref is displayed separately as `EXPIRED`, but is not treated as an active claim.

`status --ready` is a **view filter**, not an execution lock: it selects cards in `proposed`, `ready`, or `in_progress`, without an active claim and with satisfied dependencies. The current implementation treats a dependency absent from active cards as satisfied; a present dependency is satisfied when its status is `local_accepted` or `done`. `claim` checks that the ID exists in configured plans, but does not itself enforce those readiness criteria. `--force` also permits an ad-hoc ID.

### Claim lifecycle

```mermaid
stateDiagram-v2
    [*] --> Absent
    Absent --> Active: claim
    Active --> Active: progress or same-owner claim
    Active --> Expired: TTL elapses
    Expired --> Active: new claim
    Active --> Absent: owner release or force
    Expired --> Absent: release
```

`Expired` is computed by the CLI from the expiry time; a background process does not automatically delete the ref.

| Operation | Behavior |
|---|---|
| `claim` | Creates or updates a claim. Defaults to `in_progress` and 240 minutes. Another worktree's active claim is rejected without `--force`. The active owner can claim again without losing recorded checks. |
| `progress` | Updates the owner's active claim, note or live status and extends the TTL. Keeps up to the latest 20 `--check` entries; `status` shows up to the latest three. If the claim is missing or expired, even `--force` cannot revive it: run `claim` first. |
| `release` | Deletes the ref using its expected OID. Another worktree's active claim requires `--force`; an expired claim can be released by another worktree. A missing claim is reported without an error. |

The following example **creates and changes a real claim**, then releases it; `T-001` must exist in a configured plan. `--check` records the operator's statement; it does not run the test.

```powershell
agent-ctl plan claim T-001 --agent codex --note "Implementing the task"
agent-ctl plan progress T-001 --check "Targeted tests passed"
agent-ctl plan status
agent-ctl plan release T-001
```

Example JSON blob for `T-001`, with illustrative values. Its ref suffix is `542d303031`, the ID's UTF-8 bytes encoded as hexadecimal.

```json
{
  "version": 2,
  "taskId": "T-001",
  "generation": "generation-example",
  "revision": "revision-example",
  "entry": {
    "worktree": "<worktree-path>",
    "agent": "codex",
    "host": "<host>",
    "liveStatus": "in_progress",
    "claimedAtUtc": "2026-12-14T10:00:00Z",
    "updatedAtUtc": "2026-12-14T10:05:00Z",
    "expiresAtUtc": "2026-12-14T14:05:00Z",
    "note": "Implementing the task",
    "checks": ["Targeted tests passed"]
  }
}
```

The CLI validates the schema version, matching IDs in the ref and blob, allowed status, timestamps, and required fields. Corrupt data or unknown fields produce an error; they are not treated as a missing claim. Version 2 adds the optional `agent` name. The CLI reads versions 1 and 2 and writes version 2. An older CLI rejects version 2 and stops its claim commands, so it cannot ignore the claim. The `host` and path can contain private information.

## Level 3. Implementation and concurrency

### How expected-old CAS works

**Compare-and-swap (CAS)** means “compare, then replace”: update a value only if it still equals the expected value. **Expected-old** is the value the command read before attempting the update. If it changed, Git rejects the operation instead of overwriting another result.

This matters when two sessions work on one claim at nearly the same time. A check performed only when reading is not enough: another process can change the claim before the write.

#### CAS terminology

| Term | Meaning for a claim |
|---|---|
| Card | A Markdown task file. Its persistent status is not the claim itself. |
| Claim | Temporary owner-worktree, expiry, status, and notes. |
| Blob | A Git object containing the claim data; it is not a commit. |
| OID | Git object identifier. Blob contents determine its OID; it is not a sequential version number. |
| Ref | A named Git pointer to the current claim blob. |
| Expected-old OID | The OID the command read and expects the ref to retain during the update. |

```mermaid
flowchart LR
    Card["Task card<br/>persistent status"]
    Ref["Claim Git ref"]
    Blob["Blob: owner, TTL,<br/>generation, revision"]
    Card -. "same task ID" .-> Ref
    Ref -- "current OID" --> Blob
```

For each task, the CLI uses `refs/agent-ctl/claims/v1/<hex-task-id>`. Linked Git worktrees of one clone share these refs; independent clones do not. Changing a claim does not automatically change the Markdown card's status.

#### A concurrent update

`OID-1`, `OID-A`, and `OID-B` below are illustrative labels, not real Git OIDs. Both operations are allowed by the ownership rules, for example when two sessions use the same worktree.

```mermaid
sequenceDiagram
    participant A as Session A
    participant G as Git ref
    participant B as Session B
    A->>G: Read ref: OID-1
    B->>G: Read ref: OID-1
    B->>G: Replace with OID-B if old is OID-1
    G-->>B: Success; ref is now OID-B
    A->>G: Replace with OID-A if old is OID-1
    G-->>A: Rejected; ref is already OID-B
```

Session A must re-read the state and investigate the conflict. Do not retry the write blindly or use `--force` as an automatic fix.

#### Create, update, and delete

The CLI sends `git update-ref --stdin` protocol commands to Git. These are **illustrative protocol lines**, not commands to run manually:

| Action | Git condition | Protocol line |
|---|---|---|
| Create a claim | The ref does not exist. | `create <ref> <new-oid>` |
| Update a claim | The ref still points to the OID read earlier. | `update <ref> <new-oid> <expected-old-oid>` |
| Release a claim | The ref still points to the OID read earlier. | `delete <ref> <expected-old-oid>` |

Before creating or updating a claim, the CLI writes a new blob and obtains its OID. CAS atomically checks and changes the **ref**; it does not turn all file operations into a transaction. If two sessions concurrently create an absent ref, only one `create` can succeed.

#### Why the record has `generation` and `revision`

An OID depends on content. Without additional markers, a record could change and later be recreated with identical contents: the ref would again have its old OID and a stale check could appear current. This is the **ABA problem**.

The CLI adds a `generation` for new claim ownership and a new `revision` for each record write. A normal update by the same active owner retains the `generation` but changes the `revision`. This makes identical repeated contents unlikely; markers based on time, PID, and a local counter are not cryptographic identity credentials.

#### Limits

- CAS protects a particular Git ref from stale updates by protocol participants; it does **not lock** task cards or other files.
- The owner is a worktree path, not an individual session. Two sessions in the same worktree can appear to be one owner. The agent name is information for people; it does not affect ownership.
- Expiry is checked against the local clock when a command runs; it does not stop a process that keeps working after expiry.
- `--force` can bypass the ownership check, but does not bypass CAS and is not authorization.
- Separate clones do not share their local ref. Special refs are not secret: an explicit refspec or mirror can transfer them.
- An error can be reported after the ref changed, including if a legacy claims file appears concurrently. Inspect the actual state; an error does not prove that the ref remained unchanged.

### Inspection and recovery

For normal inspection, use `agent-ctl plan status`. To inspect refs and the blob at a displayed OID without making changes:

```powershell
git for-each-ref --format='%(refname) %(objectname)' refs/agent-ctl/claims/
git cat-file -p <OID>
```

Replace `<OID>` with the actual value. Blob output can contain local paths, hostnames, and notes; review it before sharing. Inspecting a ref does not change the claim.

If the CLI reports a conflict, re-read `status` and check the owner. Do not delete unknown refs or run old and new binaries concurrently.

**Corrupt claim.** One corrupt or incompatible claim blocks all claim commands. Stop every process that writes claims, preserve the ref/blob OID outside the repository, and inspect the exact ref and its OID. Only after inspection, delete that ref with `git update-ref -d <exact-ref> <expected-old-oid>` and check `agent-ctl plan status`. Do not automatically delete a ref whose contents are unknown.

**Legacy JSON storage.** Migration is not automatic and does not import temporary claims; re-claim needed tasks after maintenance. Stop every old writer in every worktree, copy and verify a backup of `agent-claims.json` outside the Git common directory, and retire the old claims. Only after confirming that no process is running, remove the old JSON and lock, start the new CLI, and check `agent-ctl plan status`.

The new CLI refuses to operate while it sees the old file or lock. Old binaries ignore refs and can recreate JSON; do not run them alongside the new version. If legacy JSON appears during an operation, the CLI may report an error **after** the ref changed. Do not retry blindly: stop old processes, inspect both stores, and restore one consistent state.

