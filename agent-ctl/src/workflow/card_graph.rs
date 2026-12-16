use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use super::graph::valid_id;

#[derive(Debug, Deserialize)]
struct SchemaHeader {
    schema_version: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CardWorkflowDefinition {
    schema_version: u32,
    scope: String,
    id: String,
    revision: String,
    initial: String,
    states: Vec<CardState>,
    transitions: Vec<CardTransition>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CardCategory {
    Pending,
    Active,
    Blocked,
    Done,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CardState {
    pub id: String,
    pub label: String,
    pub category: CardCategory,
    pub status: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CardTransition {
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub requires: Vec<String>,
    #[serde(default)]
    pub steps: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DependencyFacts {
    pub unresolved: Vec<String>,
    pub incomplete: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TransitionBlockReason {
    DependencyFactsUnavailable,
    UnresolvedDependencies(Vec<String>),
    IncompleteDependencies(Vec<String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitionOption {
    pub target: String,
    pub allowed: bool,
    pub reasons: Vec<TransitionBlockReason>,
}

#[derive(Debug)]
pub enum CardWorkflowError {
    InvalidToml(toml::de::Error),
    UnsupportedSchema(u32),
    InvalidScope(String),
    InvalidWorkflowId,
    EmptyRevision,
    InvalidStateId(String),
    EmptyStateLabel(String),
    InvalidStatusMapping {
        state_id: String,
        category: CardCategory,
        status: String,
    },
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
    DuplicateCondition {
        from: String,
        to: String,
        condition: String,
    },
    UnknownCondition {
        from: String,
        to: String,
        condition: String,
    },
    EmptyTransitionStep {
        from: String,
        to: String,
    },
    UnreachableStates {
        initial: String,
        states: Vec<String>,
    },
    UnknownCurrentState(String),
}

impl fmt::Display for CardWorkflowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidToml(error) => write!(formatter, "invalid card workflow TOML: {error}"),
            Self::UnsupportedSchema(version) => write!(
                formatter,
                "unsupported card workflow schema version {version}; expected 2"
            ),
            Self::InvalidScope(scope) => {
                write!(
                    formatter,
                    "card workflow scope must be \"card\", found {scope:?}"
                )
            }
            Self::InvalidWorkflowId => write!(
                formatter,
                "workflow id must use lowercase ASCII letters, digits, '-' or '_'"
            ),
            Self::EmptyRevision => write!(formatter, "workflow revision must not be empty"),
            Self::InvalidStateId(id) => write!(formatter, "invalid state id {id:?}"),
            Self::EmptyStateLabel(id) => write!(formatter, "state {id} has an empty label"),
            Self::InvalidStatusMapping {
                state_id,
                category,
                status,
            } => write!(
                formatter,
                "state {state_id} maps category {category:?} to invalid status {status:?}"
            ),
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
            Self::DuplicateCondition {
                from,
                to,
                condition,
            } => write!(
                formatter,
                "transition {from} -> {to} repeats condition {condition:?}"
            ),
            Self::UnknownCondition {
                from,
                to,
                condition,
            } => write!(
                formatter,
                "transition {from} -> {to} uses unknown condition {condition:?}"
            ),
            Self::EmptyTransitionStep { from, to } => {
                write!(formatter, "transition {from} -> {to} has an empty step")
            }
            Self::UnreachableStates { initial, states } => write!(
                formatter,
                "states unreachable from {initial}: {}",
                states.join(", ")
            ),
            Self::UnknownCurrentState(state) => {
                write!(formatter, "unknown current card state {state:?}")
            }
        }
    }
}

impl std::error::Error for CardWorkflowError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidToml(error) => Some(error),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct CardWorkflow {
    pub id: String,
    pub revision: String,
    pub initial: String,
    pub states: Vec<CardState>,
    pub transitions: Vec<CardTransition>,
}

impl CardWorkflow {
    pub fn validate(text: &str) -> Result<Self, CardWorkflowError> {
        let header: SchemaHeader = toml::from_str(text).map_err(CardWorkflowError::InvalidToml)?;
        if header.schema_version != 2 {
            return Err(CardWorkflowError::UnsupportedSchema(header.schema_version));
        }

        let definition: CardWorkflowDefinition =
            toml::from_str(text).map_err(CardWorkflowError::InvalidToml)?;
        if definition.schema_version != 2 {
            return Err(CardWorkflowError::UnsupportedSchema(
                definition.schema_version,
            ));
        }
        if definition.scope != "card" {
            return Err(CardWorkflowError::InvalidScope(definition.scope));
        }
        if !valid_id(&definition.id) {
            return Err(CardWorkflowError::InvalidWorkflowId);
        }
        if definition.revision.trim().is_empty() {
            return Err(CardWorkflowError::EmptyRevision);
        }

        let mut state_ids = BTreeSet::new();
        for state in &definition.states {
            if !valid_id(&state.id) {
                return Err(CardWorkflowError::InvalidStateId(state.id.clone()));
            }
            if state.label.trim().is_empty() {
                return Err(CardWorkflowError::EmptyStateLabel(state.id.clone()));
            }
            if !valid_status_mapping(&state.category, &state.status) {
                return Err(CardWorkflowError::InvalidStatusMapping {
                    state_id: state.id.clone(),
                    category: state.category.clone(),
                    status: state.status.clone(),
                });
            }
            if !state_ids.insert(state.id.as_str()) {
                return Err(CardWorkflowError::DuplicateStateId(state.id.clone()));
            }
        }
        if !state_ids.contains(definition.initial.as_str()) {
            return Err(CardWorkflowError::UnknownInitialState(
                definition.initial.clone(),
            ));
        }

        let mut edges = BTreeSet::new();
        let mut graph: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for transition in &definition.transitions {
            let from = transition.from.as_str();
            let to = transition.to.as_str();
            if !state_ids.contains(from) || !state_ids.contains(to) {
                return Err(CardWorkflowError::UnknownTransitionState {
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
            if !edges.insert((from, to)) {
                return Err(CardWorkflowError::DuplicateTransition {
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
            let mut conditions = BTreeSet::new();
            for condition in &transition.requires {
                if !conditions.insert(condition.as_str()) {
                    return Err(CardWorkflowError::DuplicateCondition {
                        from: from.to_string(),
                        to: to.to_string(),
                        condition: condition.clone(),
                    });
                }
                if condition != "dependencies_done" {
                    return Err(CardWorkflowError::UnknownCondition {
                        from: from.to_string(),
                        to: to.to_string(),
                        condition: condition.clone(),
                    });
                }
            }
            if transition.steps.iter().any(|step| step.trim().is_empty()) {
                return Err(CardWorkflowError::EmptyTransitionStep {
                    from: from.to_string(),
                    to: to.to_string(),
                });
            }
            graph.entry(from).or_default().push(to);
        }

        let mut reached = BTreeSet::new();
        let mut pending = VecDeque::from([definition.initial.as_str()]);
        while let Some(state) = pending.pop_front() {
            if reached.insert(state) {
                if let Some(next) = graph.get(state) {
                    pending.extend(next.iter().copied());
                }
            }
        }
        let unreachable: Vec<_> = state_ids
            .difference(&reached)
            .map(|state| (*state).to_string())
            .collect();
        if !unreachable.is_empty() {
            return Err(CardWorkflowError::UnreachableStates {
                initial: definition.initial,
                states: unreachable,
            });
        }

        Ok(Self {
            id: definition.id,
            revision: definition.revision,
            initial: definition.initial,
            states: definition.states,
            transitions: definition.transitions,
        })
    }

    pub fn transition_options(
        &self,
        current: &str,
        dependency_facts: Option<&DependencyFacts>,
    ) -> Result<Vec<TransitionOption>, CardWorkflowError> {
        if !self.states.iter().any(|state| state.id == current) {
            return Err(CardWorkflowError::UnknownCurrentState(current.to_string()));
        }

        Ok(self
            .transitions
            .iter()
            .filter(|transition| transition.from == current)
            .map(|transition| {
                let mut reasons = Vec::new();
                if transition
                    .requires
                    .iter()
                    .any(|condition| condition == "dependencies_done")
                {
                    match dependency_facts {
                        None => reasons.push(TransitionBlockReason::DependencyFactsUnavailable),
                        Some(facts) => {
                            if !facts.unresolved.is_empty() {
                                reasons.push(TransitionBlockReason::UnresolvedDependencies(
                                    facts.unresolved.clone(),
                                ));
                            }
                            if !facts.incomplete.is_empty() {
                                reasons.push(TransitionBlockReason::IncompleteDependencies(
                                    facts.incomplete.clone(),
                                ));
                            }
                        }
                    }
                }
                TransitionOption {
                    target: transition.to.clone(),
                    allowed: reasons.is_empty(),
                    reasons,
                }
            })
            .collect())
    }
}

fn valid_status_mapping(category: &CardCategory, status: &str) -> bool {
    match category {
        CardCategory::Pending => matches!(status, "proposed" | "ready" | "deferred"),
        CardCategory::Active => status == "in_progress",
        CardCategory::Blocked => status == "blocked",
        CardCategory::Done => matches!(status, "local_accepted" | "done"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD_GRAPH: &str = include_str!("../../../docs/workflows/cards-v1.toml");

    #[test]
    fn validates_custom_card_graph_with_review_and_pause_resume_cycle() {
        let workflow = CardWorkflow::validate(CARD_GRAPH).expect("valid card graph");

        assert_eq!(workflow.initial, "queue");
        assert!(workflow
            .transitions
            .iter()
            .any(|transition| { transition.from == "doing" && transition.to == "review" }));
        assert!(workflow
            .transitions
            .iter()
            .any(|transition| { transition.from == "review" && transition.to == "doing" }));
        assert!(workflow
            .transitions
            .iter()
            .any(|transition| { transition.from == "doing" && transition.to == "blocked" }));
        assert!(workflow
            .transitions
            .iter()
            .any(|transition| { transition.from == "blocked" && transition.to == "doing" }));
    }

    #[test]
    fn dependency_guard_denies_unresolved_or_incomplete_facts_without_changing_state() {
        let workflow = CardWorkflow::validate(CARD_GRAPH).expect("valid card graph");
        let current = workflow.initial.as_str();
        let unresolved = DependencyFacts {
            unresolved: vec!["T-404".to_string()],
            incomplete: Vec::new(),
        };
        let options = workflow
            .transition_options(current, Some(&unresolved))
            .expect("transition options");
        assert!(!options[0].allowed);
        assert_eq!(
            options[0].reasons,
            vec![TransitionBlockReason::UnresolvedDependencies(vec![
                "T-404".to_string()
            ])]
        );
        assert_eq!(current, "queue");

        let incomplete = DependencyFacts {
            unresolved: Vec::new(),
            incomplete: vec!["T-102".to_string()],
        };
        let options = workflow
            .transition_options(current, Some(&incomplete))
            .expect("transition options");
        assert!(!options[0].allowed);
        assert_eq!(
            options[0].reasons,
            vec![TransitionBlockReason::IncompleteDependencies(vec![
                "T-102".to_string()
            ])]
        );
    }

    #[test]
    fn dependency_guard_requires_facts_and_allows_only_a_fully_resolved_set() {
        let workflow = CardWorkflow::validate(CARD_GRAPH).expect("valid card graph");
        let unavailable = workflow
            .transition_options("queue", None)
            .expect("transition options");
        assert_eq!(
            unavailable[0].reasons,
            vec![TransitionBlockReason::DependencyFactsUnavailable]
        );

        let complete = DependencyFacts {
            unresolved: Vec::new(),
            incomplete: Vec::new(),
        };
        let allowed = workflow
            .transition_options("queue", Some(&complete))
            .expect("transition options");
        assert!(allowed[0].allowed);
        assert!(allowed[0].reasons.is_empty());
    }

    #[test]
    fn rejects_unknown_conditions_invalid_status_mappings_and_schema_one() {
        let unknown_condition = CARD_GRAPH.replace(
            "requires = [\"dependencies_done\"]",
            "requires = [\"human_approval\"]",
        );
        assert!(matches!(
            CardWorkflow::validate(&unknown_condition),
            Err(CardWorkflowError::UnknownCondition { .. })
        ));

        let invalid_mapping = CARD_GRAPH.replace(
            "category = \"pending\"\nstatus = \"ready\"",
            "category = \"pending\"\nstatus = \"blocked\"",
        );
        assert!(matches!(
            CardWorkflow::validate(&invalid_mapping),
            Err(CardWorkflowError::InvalidStatusMapping { .. })
        ));

        let schema_one = CARD_GRAPH.replace("schema_version = 2", "schema_version = 1");
        assert!(matches!(
            CardWorkflow::validate(&schema_one),
            Err(CardWorkflowError::UnsupportedSchema(1))
        ));
    }

    #[test]
    fn accepts_the_documented_statuses_for_pending_and_done_categories() {
        for status in ["proposed", "ready", "deferred"] {
            let definition = CARD_GRAPH.replace(
                "category = \"pending\"\nstatus = \"ready\"",
                &format!("category = \"pending\"\nstatus = {status:?}"),
            );
            CardWorkflow::validate(&definition)
                .unwrap_or_else(|error| panic!("pending status {status:?}: {error}"));
        }

        let accepted = CARD_GRAPH.replace(
            "category = \"done\"\nstatus = \"done\"",
            "category = \"done\"\nstatus = \"local_accepted\"",
        );
        CardWorkflow::validate(&accepted).expect("local_accepted is valid for done");
    }

    #[test]
    fn rejects_unknown_edges_duplicate_transitions_and_unreachable_states() {
        let unknown_edge = CARD_GRAPH.replace(
            "from = \"review\"\nto = \"done\"",
            "from = \"review\"\nto = \"missing\"",
        );
        assert!(matches!(
            CardWorkflow::validate(&unknown_edge),
            Err(CardWorkflowError::UnknownTransitionState { .. })
        ));

        let duplicate_edge = CARD_GRAPH.replace(
            "from = \"review\"\nto = \"done\"",
            "from = \"review\"\nto = \"doing\"",
        );
        assert!(matches!(
            CardWorkflow::validate(&duplicate_edge),
            Err(CardWorkflowError::DuplicateTransition { .. })
        ));

        let unreachable = CARD_GRAPH.replace(
            "[[states]]\nid = \"done\"",
            "[[states]]\nid = \"orphan\"\nlabel = \"Orphan\"\ncategory = \"pending\"\nstatus = \"proposed\"\n\n[[states]]\nid = \"done\"",
        );
        assert!(matches!(
            CardWorkflow::validate(&unreachable),
            Err(CardWorkflowError::UnreachableStates { .. })
        ));
    }
}
