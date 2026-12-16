use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Workflow {
    #[serde(rename = "schema_version")]
    _schema_version: u32,
    pub(super) id: String,
    pub(super) revision: String,
    pub(super) initial: String,
    pub(super) states: Vec<State>,
    pub(super) transitions: Vec<Transition>,
}

#[derive(Deserialize)]
struct SchemaHeader {
    schema_version: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct State {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) category: Category,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Category {
    Pending,
    Active,
    Blocked,
    Done,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transition {
    pub(super) from: String,
    pub(super) to: String,
    #[serde(default)]
    pub(super) steps: Vec<String>,
}

#[derive(Debug)]
pub(super) enum WorkflowError {
    InvalidToml(toml::de::Error),
    UnsupportedSchema(u32),
    InvalidWorkflowId,
    EmptyRevision,
    InvalidStateId(String),
    EmptyStateLabel(String),
    DuplicateStateId(String),
    UnknownInitialState(String),
    UnknownTransitionState {
        from: String,
        to: String,
    },
    DuplicateTransition {
        from: String,
        to: String,
    },
    EmptyTransitionStep {
        from: String,
        to: String,
    },
    UnreachableStates {
        initial: String,
        states: Vec<String>,
    },
    UnknownCurrentState {
        workflow_id: String,
        current: String,
    },
    TransitionNotAllowed {
        workflow_id: String,
        from: String,
        to: String,
    },
}

impl fmt::Display for WorkflowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToml(error) => write!(formatter, "invalid workflow TOML: {error}"),
            Self::UnsupportedSchema(version) => write!(
                formatter,
                "unsupported workflow schema version {version}; expected 1"
            ),
            Self::InvalidWorkflowId => write!(
                formatter,
                "workflow id must use lowercase ASCII letters, digits, '-' or '_'"
            ),
            Self::EmptyRevision => write!(formatter, "workflow revision must not be empty"),
            Self::InvalidStateId(id) => write!(formatter, "invalid state id {id:?}"),
            Self::EmptyStateLabel(id) => write!(formatter, "state {id} has an empty label"),
            Self::DuplicateStateId(id) => write!(formatter, "duplicate state id {id}"),
            Self::UnknownInitialState(initial) => {
                write!(formatter, "initial state {initial:?} is not defined")
            }
            Self::UnknownTransitionState { from, to } => {
                write!(
                    formatter,
                    "transition {from} -> {to} references an unknown state"
                )
            }
            Self::DuplicateTransition { from, to } => {
                write!(formatter, "duplicate transition {from} -> {to}")
            }
            Self::EmptyTransitionStep { from, to } => {
                write!(formatter, "transition {from} -> {to} has an empty step")
            }
            Self::UnreachableStates { initial, states } => write!(
                formatter,
                "states unreachable from {initial}: {}",
                states.join(", ")
            ),
            Self::UnknownCurrentState {
                workflow_id,
                current,
            } => write!(
                formatter,
                "workflow {workflow_id} has unknown current state {current:?}"
            ),
            Self::TransitionNotAllowed {
                workflow_id,
                from,
                to,
            } => write!(
                formatter,
                "transition {from} -> {to} is not allowed by workflow {workflow_id}"
            ),
        }
    }
}

impl Workflow {
    pub(super) fn validate(text: &str) -> Result<Self, WorkflowError> {
        let header: SchemaHeader = toml::from_str(text).map_err(WorkflowError::InvalidToml)?;
        if header.schema_version != 1 {
            return Err(WorkflowError::UnsupportedSchema(header.schema_version));
        }
        let workflow: Self = toml::from_str(text).map_err(WorkflowError::InvalidToml)?;
        if !valid_id(&workflow.id) {
            return Err(WorkflowError::InvalidWorkflowId);
        }
        if workflow.revision.trim().is_empty() {
            return Err(WorkflowError::EmptyRevision);
        }

        let mut states = BTreeSet::new();
        for state in &workflow.states {
            if !valid_id(&state.id) {
                return Err(WorkflowError::InvalidStateId(state.id.clone()));
            }
            if state.label.trim().is_empty() {
                return Err(WorkflowError::EmptyStateLabel(state.id.clone()));
            }
            if !states.insert(state.id.as_str()) {
                return Err(WorkflowError::DuplicateStateId(state.id.clone()));
            }
        }
        if !states.contains(workflow.initial.as_str()) {
            return Err(WorkflowError::UnknownInitialState(workflow.initial.clone()));
        }

        let mut edges = BTreeSet::new();
        let mut graph: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for transition in &workflow.transitions {
            let from = transition.from.as_str();
            let to = transition.to.as_str();
            if !states.contains(from) || !states.contains(to) {
                return Err(WorkflowError::UnknownTransitionState {
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
            if !edges.insert((from, to)) {
                return Err(WorkflowError::DuplicateTransition {
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
            if transition.steps.iter().any(|step| step.trim().is_empty()) {
                return Err(WorkflowError::EmptyTransitionStep {
                    from: from.to_string(),
                    to: to.to_string(),
                });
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
        let unreachable: Vec<_> = states
            .difference(&reached)
            .map(|state| (*state).to_string())
            .collect();
        if !unreachable.is_empty() {
            return Err(WorkflowError::UnreachableStates {
                initial: workflow.initial.clone(),
                states: unreachable,
            });
        }

        Ok(workflow)
    }

    pub(super) fn allowed_targets(&self, current: &str) -> Result<Vec<&str>, WorkflowError> {
        if !self.states.iter().any(|state| state.id == current) {
            return Err(WorkflowError::UnknownCurrentState {
                workflow_id: self.id.clone(),
                current: current.to_string(),
            });
        }

        Ok(self
            .transitions
            .iter()
            .filter(|transition| transition.from == current)
            .map(|transition| transition.to.as_str())
            .collect())
    }

    pub(super) fn check_transition(
        &self,
        current: &str,
        target: &str,
    ) -> Result<(), WorkflowError> {
        if self
            .allowed_targets(current)?
            .into_iter()
            .any(|allowed| allowed == target)
        {
            Ok(())
        } else {
            Err(WorkflowError::TransitionNotAllowed {
                workflow_id: self.id.clone(),
                from: current.to_string(),
                to: target.to_string(),
            })
        }
    }
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == b'_' || ch == b'-')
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
    fn validates_cycles_and_returns_ordered_allowed_targets() {
        let workflow = Workflow::validate(VALID).unwrap();
        assert_eq!(
            workflow.allowed_targets("proposed").unwrap(),
            vec!["accepted"]
        );
        assert_eq!(
            workflow.allowed_targets("accepted").unwrap(),
            vec!["proposed"]
        );
        assert!(workflow.check_transition("accepted", "proposed").is_ok());
        assert_eq!(workflow.transitions[0].steps[0], "Ask the user to review.");
    }

    #[test]
    fn reports_invalid_targets_and_unknown_current_states() {
        let workflow = Workflow::validate(VALID).unwrap();
        let error = workflow
            .check_transition("proposed", "missing")
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "transition proposed -> missing is not allowed by workflow review"
        );

        let error = workflow.allowed_targets("missing").unwrap_err();
        assert_eq!(
            error.to_string(),
            "workflow review has unknown current state \"missing\""
        );
    }

    #[test]
    fn rejects_unreachable_states_and_preserves_blocked_category() {
        let unreachable = VALID.replace(
            "[[states]]\nid = \"accepted\"",
            "[[states]]\nid = \"waiting\"\nlabel = \"Waiting\"\ncategory = \"blocked\"\n[[states]]\nid = \"accepted\"",
        );
        assert!(matches!(
            Workflow::validate(&unreachable),
            Err(WorkflowError::UnreachableStates { .. })
        ));

        let blocked = VALID
            .replace("accepted", "blocked")
            .replace("label = \"Accepted\"", "label = \"Blocked\"")
            .replace("category = \"done\"", "category = \"blocked\"");
        let workflow = Workflow::validate(&blocked).unwrap();
        assert!(matches!(&workflow.states[1].category, Category::Blocked));
        assert_eq!(
            workflow.allowed_targets("proposed").unwrap(),
            vec!["blocked"]
        );
        assert_eq!(
            workflow.allowed_targets("blocked").unwrap(),
            vec!["proposed"]
        );
        assert!(workflow.check_transition("proposed", "blocked").is_ok());
        assert!(workflow.check_transition("blocked", "proposed").is_ok());
    }

    #[test]
    fn reports_schema_and_graph_validation_errors() {
        for (text, expected) in [
            (
                VALID.replace("schema_version = 1", "schema_version = 2"),
                "unsupported workflow schema version 2; expected 1",
            ),
            (
                VALID.replace("to = \"accepted\"", "to = \"missing\""),
                "transition proposed -> missing references an unknown state",
            ),
            (
                VALID.replace("id = \"accepted\"", "id = \"proposed\""),
                "duplicate state id proposed",
            ),
            (
                VALID.replace("to = \"accepted\"", "to = \"proposed\""),
                "states unreachable from proposed: accepted",
            ),
        ] {
            assert_eq!(Workflow::validate(&text).unwrap_err().to_string(), expected);
        }

        let error = Workflow::validate(&VALID.replace("steps = [", "requires = ["))
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with("invalid workflow TOML: "),
            "expected the TOML parser diagnostic to be preserved, got {error:?}"
        );
    }
}
