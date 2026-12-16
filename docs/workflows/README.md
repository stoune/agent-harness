# Example development processes

These examples help you compare two planning styles, inspect their steps, and
try state transitions with the workflow CLI.
The [template instructions](../../template/AGENTS.md.jinja) and the generated
project instructions remain the sources of the actual guidance.

## Lite: a small change or one task card

[lite.toml](./lite.toml) starts with a request and has two paths:

1. **Micro:** for clear behavior in at most two files, state the goal, files,
   and checks in chat; implement and verify without planning documents.
2. **Feature:** for a larger change or a user-experience edge case, clarify
   the request, prepare one task card, confirm it, then implement and verify.
   The task skill uses a compact card in chat when the roadmap is disabled.

For example, correcting a clear typo can follow the micro path; adding a
multi-file feature can follow the feature path. If implementation changes the
agreed scope, return to the card. Record significant technical choices if the
decision journal is enabled. For a high-risk change, flag the risk and ask
whether a focused technical proposal is needed. The task path includes a
`blocked` state that returns to implementation after the blocker is resolved.

## Standard: separate requirements and technical design

[standard.toml](./standard.toml) illustrates a more structured path:

1. Agree on a product requirement: what the user needs and why. It may be
   written as a product requirements document (PRD), but an approved
   requirement can also be the starting point.
2. Prepare a request for comments (RFC): a technical proposal explaining
   architecture, interfaces, failure modes, and checks. Return to the
   requirements if clarification is needed.
3. After the RFC is accepted, split a multi-file implementation into
   independent, file-disjoint task cards and synchronize and validate the
   roadmap, or list verifiable slices if the roadmap is not enabled. Implement
   and verify; revisit the proposal if the design changes.

For example, a new synchronization feature could begin with an agreed
requirement, then an RFC describing storage and conflicts, followed by
implementation slices. Document substantial architectural decisions separately
when needed. This example does not require every request to produce both a
standalone PRD and RFC; it illustrates the structured path when chosen.

## Shared card lifecycle

[cards-v1.toml](./cards-v1.toml) is a schema 2 card graph, separate from the
schema 1 process examples above. It includes a review return path, a blocked
pause/resume path, and a `dependencies_done` guard. The guard evaluator uses
dependency facts supplied by its caller; it does not read or modify task cards.
The current file-based workflow CLI still accepts schema 1 only.

## Try the workflow CLI

Follow the commands in the
[reference](../reference.md#workflow-definitions-workflow) to build the CLI
and run `workflow validate` and `workflow show` on both files. Validation
checks the document schema and graph, such as unknown states and unreachable
states. Show prints states, transitions, and their instructions.

To try a real transition, run `workflow start` on a definition and a new
instance path, then run `workflow transition` with one of its declared target
states. Use a fresh instance filename for each trial because `start` does not
overwrite an existing file. `workflow status` reads the persisted current state. An instance is
bound to the exact definition content and becomes stale if that file changes.
The CLI changes state only; it does not run instructions, verify approvals,
or update task-card status.

Before finishing code changes, run the repository fast gates. Before a commit
or publication, run the staged privacy scan. The instructions and branch
choices are text for people and agents. The CLI does not verify approval,
attach a workflow to task cards, or generate these files in new projects. A
successful transition therefore does not prove that the full process works
end to end.
