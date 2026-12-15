use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Workflow {
    #[serde(rename = "schema_version")]
    _schema_version: u32,
    id: String,
    revision: String,
    initial: String,
    states: Vec<State>,
    transitions: Vec<Transition>,
}

#[derive(Deserialize)]
struct SchemaHeader {
    schema_version: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    id: String,
    label: String,
    category: Category,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Category {
    Pending,
    Active,
    Blocked,
    Done,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Transition {
    from: String,
    to: String,
    #[serde(default)]
    steps: Vec<String>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_' || ch == b'-')
}

fn validate(text: &str) -> Result<Workflow, String> {
    let header: SchemaHeader =
        toml::from_str(text).map_err(|error| format!("invalid workflow TOML: {error}"))?;
    if header.schema_version != 1 {
        return Err(format!(
            "unsupported workflow schema version {}; expected 1",
            header.schema_version
        ));
    }
    let workflow: Workflow =
        toml::from_str(text).map_err(|error| format!("invalid workflow TOML: {error}"))?;
    if !valid_id(&workflow.id) {
        return Err("workflow id must use lowercase ASCII letters, digits, '-' or '_'".into());
    }
    if workflow.revision.trim().is_empty() {
        return Err("workflow revision must not be empty".into());
    }
    let mut states = BTreeSet::new();
    for state in &workflow.states {
        if !valid_id(&state.id) {
            return Err(format!("invalid state id {:?}", state.id));
        }
        if state.label.trim().is_empty() {
            return Err(format!("state {} has an empty label", state.id));
        }
        if !states.insert(state.id.as_str()) {
            return Err(format!("duplicate state id {}", state.id));
        }
    }
    if !states.contains(workflow.initial.as_str()) {
        return Err(format!(
            "initial state {:?} is not defined",
            workflow.initial
        ));
    }
    let mut edges = BTreeSet::new();
    let mut graph: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for transition in &workflow.transitions {
        let from = transition.from.as_str();
        let to = transition.to.as_str();
        if !states.contains(from) || !states.contains(to) {
            return Err(format!(
                "transition {from} -> {to} references an unknown state"
            ));
        }
        if !edges.insert((from, to)) {
            return Err(format!("duplicate transition {from} -> {to}"));
        }
        if transition.steps.iter().any(|step| step.trim().is_empty()) {
            return Err(format!("transition {from} -> {to} has an empty step"));
        }
        graph.entry(from).or_default().push(to);
    }
    let mut reached = BTreeSet::new();
    let mut pending = VecDeque::from([workflow.initial.as_str()]);
    while let Some(state) = pending.pop_front() {
        if reached.insert(state) {
            if let Some(next) = graph.get(state) {
                pending.extend(next.iter().copied());
            }
        }
    }
    let unreachable: Vec<_> = states.difference(&reached).copied().collect();
    if !unreachable.is_empty() {
        return Err(format!(
            "states unreachable from {}: {}",
            workflow.initial,
            unreachable.join(", ")
        ));
    }
    Ok(workflow)
}

pub fn run(args: &[String]) -> Result<(), String> {
    if args.len() != 2 || !matches!(args[0].as_str(), "validate" | "show") {
        return Err("usage: agent-ctl workflow <validate|show> <FILE>".into());
    }
    let path = Path::new(&args[1]);
    let text = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let workflow = validate(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    if args[0] == "validate" {
        println!(
            "Workflow {} revision {} is valid.",
            workflow.id, workflow.revision
        );
    } else {
        println!("Workflow: {} (revision {})", workflow.id, workflow.revision);
        println!("Initial: {}", workflow.initial);
        println!("States:");
        for state in &workflow.states {
            println!("  {}: {} ({:?})", state.id, state.label, state.category);
        }
        println!("Transitions:");
        for transition in &workflow.transitions {
            println!("  {} -> {}", transition.from, transition.to);
            for step in &transition.steps {
                println!("    - {step}");
            }
        }
        println!("Steps are instructions only; no conditions or transitions are enforced.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"
schema_version = 1
id = "review"
revision = "1"
initial = "proposed"
[[states]]
id = "proposed"
label = "Proposed"
category = "pending"
[[states]]
id = "accepted"
label = "Accepted"
category = "done"
[[transitions]]
from = "proposed"
to = "accepted"
steps = ["Ask the user to review."]
[[transitions]]
from = "accepted"
to = "proposed"
"#;

    #[test]
    fn validates_cycles_and_steps_without_executing_them() {
        let workflow = validate(VALID).unwrap();
        assert_eq!(workflow.transitions.len(), 2);
        assert_eq!(workflow.transitions[0].steps[0], "Ask the user to review.");
    }

    #[test]
    fn rejects_bad_graphs_and_unsupported_rules() {
        for (text, expected) in [
            (
                VALID.replace(
                    "schema_version = 1",
                    "schema_version = 2\nfuture_field = true",
                ),
                "unsupported workflow schema",
            ),
            (
                VALID.replace("to = \"accepted\"", "to = \"missing\""),
                "unknown state",
            ),
            (
                VALID.replace("id = \"accepted\"", "id = \"proposed\""),
                "duplicate state",
            ),
            (
                VALID.replace("to = \"accepted\"", "to = \"proposed\""),
                "unreachable",
            ),
            (VALID.replace("steps = [", "requires = ["), "unknown field"),
        ] {
            assert!(validate(&text).unwrap_err().contains(expected));
        }
    }
}
