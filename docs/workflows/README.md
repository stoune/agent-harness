# Example development processes

These examples help you compare two planning styles and inspect their steps
with the prototype workflow command. They do not execute or enforce a process.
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
whether a focused technical proposal is needed.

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

## Try the prototype

Follow the commands in the [reference](../reference.md#workflow-definitions-workflow)
to build the CLI and run `workflow validate` and `workflow show` on both files.
Validation checks the document schema and graph, such as unknown states and
unreachable states. Show prints states, transitions, and their instructions.
For a negative test, copy a file, change a transition target to an undefined
state, and validate the copy.

Before finishing code changes, run the repository fast gates. Before a commit
or publication, run the staged privacy scan. The instructions and branch
choices are text for people and agents: the
prototype does not execute transitions, verify approval, attach a workflow to
task cards, or generate these files in new projects. A successful validation
therefore does not prove that the real process works end to end.
