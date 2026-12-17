use crate::workflow::card_graph::{CardState, CardWorkflow, DependencyFacts};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::{
    parse_frontmatter_text, strip_inline_comment, RawFrontmatter, TaskCard, CLOSED_STATUSES,
};

const BINDING_FIELDS: [&str; 4] = [
    "workflow_id",
    "workflow_revision",
    "workflow_sha256",
    "workflow_state",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CardBinding {
    pub workflow_id: String,
    pub workflow_revision: String,
    pub workflow_sha256: String,
    pub workflow_state: String,
}

#[derive(Debug)]
pub enum CardBindingError {
    Frontmatter(String),
    InvalidFieldType(String),
    PartialBinding(Vec<&'static str>),
    EmptyField(&'static str),
    InvalidSha256(String),
    WorkflowMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
    UnknownState(String),
    MissingStatus,
    StatusMismatch {
        state: String,
        expected: String,
        actual: String,
    },
    InvalidScalarValue(&'static str),
}

impl fmt::Display for CardBindingError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frontmatter(message) => formatter.write_str(message),
            Self::InvalidFieldType(field) => {
                write!(formatter, "{field} must be a scalar frontmatter value")
            }
            Self::PartialBinding(fields) => write!(
                formatter,
                "partial workflow binding; missing fields: {}",
                fields.join(", ")
            ),
            Self::EmptyField(field) => write!(formatter, "{field} must not be empty"),
            Self::InvalidSha256(value) => {
                write!(
                    formatter,
                    "workflow_sha256 must be 64 lowercase hex digits, found {value:?}"
                )
            }
            Self::WorkflowMismatch {
                field,
                expected,
                actual,
            } => write!(
                formatter,
                "workflow binding mismatch for {field}: expected {expected:?}, found {actual:?}"
            ),
            Self::UnknownState(state) => {
                write!(formatter, "workflow binding has unknown state {state:?}")
            }
            Self::MissingStatus => write!(formatter, "card is missing scalar status"),
            Self::StatusMismatch {
                state,
                expected,
                actual,
            } => write!(
                formatter,
                "card status {actual:?} does not match workflow state {state:?} status {expected:?}"
            ),
            Self::InvalidScalarValue(field) => write!(
                formatter,
                "cannot write {field}: workflow metadata must not contain line breaks"
            ),
        }
    }
}

impl std::error::Error for CardBindingError {}

#[derive(Debug, Eq, PartialEq)]
pub enum DependencyResolutionError {
    Duplicate(String),
    Missing(String),
    Ambiguous { task_id: String, paths: Vec<String> },
}

impl fmt::Display for DependencyResolutionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(task_id) => {
                write!(formatter, "dependency {task_id:?} is listed more than once")
            }
            Self::Missing(task_id) => {
                write!(
                    formatter,
                    "dependency {task_id:?} does not exist in active plans or archive"
                )
            }
            Self::Ambiguous { task_id, paths } => write!(
                formatter,
                "dependency {task_id:?} resolves to multiple cards: {}",
                paths.join(", ")
            ),
        }
    }
}

impl std::error::Error for DependencyResolutionError {}

pub(super) fn parse_binding_fields(
    frontmatter: &RawFrontmatter,
    source_label: &str,
) -> Result<Option<CardBinding>, String> {
    parse_binding(frontmatter).map_err(|error| format!("{source_label}: {error}"))
}

fn parse_binding(frontmatter: &RawFrontmatter) -> Result<Option<CardBinding>, CardBindingError> {
    let mut values = BTreeMap::new();
    let mut present = Vec::new();
    for field in BINDING_FIELDS {
        if frontmatter.lists.contains_key(field) {
            return Err(CardBindingError::InvalidFieldType(field.to_string()));
        }
        if let Some(value) = frontmatter.scalars.get(field) {
            present.push(field);
            if value.trim().is_empty() {
                return Err(CardBindingError::EmptyField(field));
            }
            values.insert(field, value.trim().to_string());
        }
    }

    if present.is_empty() {
        return Ok(None);
    }
    let missing: Vec<_> = BINDING_FIELDS
        .into_iter()
        .filter(|field| !present.contains(field))
        .collect();
    if !missing.is_empty() {
        return Err(CardBindingError::PartialBinding(missing));
    }

    let binding = CardBinding {
        workflow_id: values["workflow_id"].clone(),
        workflow_revision: values["workflow_revision"].clone(),
        workflow_sha256: values["workflow_sha256"].clone(),
        workflow_state: values["workflow_state"].clone(),
    };
    if !is_sha256(&binding.workflow_sha256) {
        return Err(CardBindingError::InvalidSha256(
            binding.workflow_sha256.clone(),
        ));
    }
    if binding.workflow_state.is_empty() {
        return Err(CardBindingError::EmptyField("workflow_state"));
    }
    Ok(Some(binding))
}

pub fn parse_card_binding(
    markdown: &str,
    source_label: &str,
) -> Result<Option<CardBinding>, CardBindingError> {
    let frontmatter =
        parse_frontmatter_text(markdown, source_label).map_err(CardBindingError::Frontmatter)?;
    parse_binding(&frontmatter)
}

pub fn validate_card_binding<'a>(
    binding: &CardBinding,
    status: &str,
    workflow: &'a CardWorkflow,
    expected_sha256: &str,
) -> Result<&'a CardState, CardBindingError> {
    for (field, expected, actual) in [
        (
            "workflow_id",
            workflow.id.as_str(),
            binding.workflow_id.as_str(),
        ),
        (
            "workflow_revision",
            workflow.revision.as_str(),
            binding.workflow_revision.as_str(),
        ),
        (
            "workflow_sha256",
            expected_sha256,
            binding.workflow_sha256.as_str(),
        ),
    ] {
        if expected != actual {
            return Err(CardBindingError::WorkflowMismatch {
                field,
                expected: expected.to_string(),
                actual: actual.to_string(),
            });
        }
    }

    let state = workflow
        .states
        .iter()
        .find(|state| state.id == binding.workflow_state)
        .ok_or_else(|| CardBindingError::UnknownState(binding.workflow_state.clone()))?;
    if state.status != status {
        return Err(CardBindingError::StatusMismatch {
            state: state.id.clone(),
            expected: state.status.clone(),
            actual: status.to_string(),
        });
    }
    Ok(state)
}

pub fn validate_card_markdown<'a>(
    markdown: &str,
    source_label: &str,
    workflow: &'a CardWorkflow,
    expected_sha256: &str,
) -> Result<Option<&'a CardState>, CardBindingError> {
    let frontmatter =
        parse_frontmatter_text(markdown, source_label).map_err(CardBindingError::Frontmatter)?;
    let Some(binding) = parse_binding(&frontmatter)? else {
        return Ok(None);
    };
    let status = frontmatter
        .scalars
        .get("status")
        .ok_or(CardBindingError::MissingStatus)?;
    validate_card_binding(&binding, status, workflow, expected_sha256).map(Some)
}

pub fn render_card_state(
    markdown: &str,
    source_label: &str,
    workflow: &CardWorkflow,
    workflow_sha256: &str,
    state_id: &str,
) -> Result<String, CardBindingError> {
    if !is_sha256(workflow_sha256) {
        return Err(CardBindingError::InvalidSha256(workflow_sha256.to_string()));
    }
    let frontmatter =
        parse_frontmatter_text(markdown, source_label).map_err(CardBindingError::Frontmatter)?;
    let status = frontmatter
        .scalars
        .get("status")
        .ok_or(CardBindingError::MissingStatus)?;
    if let Some(binding) = parse_binding(&frontmatter)? {
        validate_card_binding(&binding, status, workflow, workflow_sha256)?;
    }

    let state = workflow
        .states
        .iter()
        .find(|state| state.id == state_id)
        .ok_or_else(|| CardBindingError::UnknownState(state_id.to_string()))?;
    let replacements = BTreeMap::from([
        ("status", state.status.as_str()),
        ("workflow_id", workflow.id.as_str()),
        ("workflow_revision", workflow.revision.as_str()),
        ("workflow_sha256", workflow_sha256),
        ("workflow_state", state.id.as_str()),
    ]);
    for (field, value) in &replacements {
        if value.contains(['\r', '\n']) {
            return Err(CardBindingError::InvalidScalarValue(field));
        }
    }
    rewrite_frontmatter_scalars(markdown, &replacements)
}

pub fn resolve_dependency_facts(
    dependencies: &[String],
    active_cards: &[TaskCard],
    archived_cards: &[TaskCard],
) -> Result<DependencyFacts, DependencyResolutionError> {
    let mut seen_dependencies = BTreeSet::new();
    let mut incomplete = Vec::new();
    for dependency in dependencies {
        if !seen_dependencies.insert(dependency.as_str()) {
            return Err(DependencyResolutionError::Duplicate(dependency.to_string()));
        }
        let matches: Vec<_> = active_cards
            .iter()
            .chain(archived_cards)
            .filter(|card| card.id == *dependency)
            .collect();
        match matches.as_slice() {
            [] => return Err(DependencyResolutionError::Missing(dependency.clone())),
            [card] if CLOSED_STATUSES.contains(&card.status.as_str()) => {}
            [card] => incomplete.push(card.id.clone()),
            cards => {
                return Err(DependencyResolutionError::Ambiguous {
                    task_id: dependency.clone(),
                    paths: cards
                        .iter()
                        .map(|card| card.path.display().to_string())
                        .collect(),
                })
            }
        }
    }
    Ok(DependencyFacts {
        unresolved: Vec::new(),
        incomplete,
    })
}

fn rewrite_frontmatter_scalars(
    markdown: &str,
    replacements: &BTreeMap<&str, &str>,
) -> Result<String, CardBindingError> {
    let lines: Vec<&str> = markdown.split_inclusive('\n').collect();
    let opening = lines
        .first()
        .map(|line| line_content(line))
        .unwrap_or_default()
        .strip_prefix('\u{feff}')
        .unwrap_or_else(|| {
            lines
                .first()
                .map(|line| line_content(line))
                .unwrap_or_default()
        });
    if opening != "---" {
        return Err(CardBindingError::Frontmatter(
            "missing opening '---' frontmatter".to_string(),
        ));
    }
    let closing = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| line_content(line) == "---")
        .map(|(index, _)| index)
        .ok_or_else(|| {
            CardBindingError::Frontmatter("missing closing '---' frontmatter".to_string())
        })?;

    let newline = lines
        .iter()
        .find_map(|line| line_ending(line))
        .unwrap_or("\n");
    let mut pending = replacements.clone();
    let mut output = String::with_capacity(markdown.len() + 128);
    for (index, line) in lines.iter().enumerate() {
        if index == closing {
            for field in BINDING_FIELDS.into_iter().chain(["status"]) {
                if let Some(value) = pending.remove(field) {
                    output.push_str(field);
                    output.push_str(": ");
                    output.push_str(value);
                    output.push_str(newline);
                }
            }
            output.push_str(line);
            continue;
        }
        if index == 0 || index > closing {
            output.push_str(line);
            continue;
        }

        let content = line_content(line);
        let Some((key, _)) = content.split_once(':') else {
            output.push_str(line);
            continue;
        };
        let key = key.trim();
        let Some(value) = pending.remove(key) else {
            output.push_str(line);
            continue;
        };
        let (prefix, _) = content.split_once(':').expect("key separator exists");
        let comment = content.split_once(':').and_then(|(_, value)| {
            let uncommented = strip_inline_comment(value);
            (uncommented.len() < value.len()).then(|| &value[uncommented.len()..])
        });
        output.push_str(prefix);
        output.push(':');
        output.push(' ');
        output.push_str(value);
        if let Some(comment) = comment {
            output.push(' ');
            output.push_str(comment);
        }
        output.push_str(line_ending(line).unwrap_or_default());
    }
    Ok(output)
}

fn line_content(line: &str) -> &str {
    line.strip_suffix('\n')
        .unwrap_or(line)
        .strip_suffix('\r')
        .unwrap_or_else(|| line.strip_suffix('\n').unwrap_or(line))
}

fn line_ending(line: &str) -> Option<&str> {
    if line.ends_with("\r\n") {
        Some("\r\n")
    } else if line.ends_with('\n') {
        Some("\n")
    } else {
        None
    }
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::card_graph::CardWorkflow;
    use std::path::PathBuf;

    const CARD_GRAPH: &str = include_str!("../../../docs/workflows/cards-v1.toml");
    const SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const CARD: &str = "---\n\
# Keep this comment.\n\
id: T-001\n\
title: \"A card\"\n\
priority: P1\n\
status: ready # legacy projection\n\
depends_on: [T-000]\n\
updated: 2026-12-16\n\
summary: Keep unrelated data\n\
custom_field: untouched\n\
---\n\
\n\
# Card body\n\
Keep this body.\n";

    fn workflow() -> CardWorkflow {
        CardWorkflow::validate(CARD_GRAPH).expect("valid card graph")
    }

    fn task_card(id: &str, status: &str, plan: &str, path: &str) -> TaskCard {
        TaskCard {
            id: id.to_string(),
            plan: plan.to_string(),
            title: id.to_string(),
            priority: "P1".to_string(),
            status: status.to_string(),
            depends_on: Vec::new(),
            updated: "2026-12-16".to_string(),
            summary: id.to_string(),
            workflow_binding: None,
            path: PathBuf::from(path),
        }
    }

    #[test]
    fn binds_exact_state_and_preserves_comments_extra_fields_and_body() {
        let workflow = workflow();
        let bound = render_card_state(CARD, "T-001.md", &workflow, SHA256, "doing")
            .expect("bind card to doing");
        assert!(bound.contains("# Keep this comment.\n"));
        assert!(bound.contains("status: in_progress # legacy projection\n"));
        assert!(bound.contains("custom_field: untouched\n"));
        assert!(bound.ends_with("# Card body\nKeep this body.\n"));
        assert!(bound.contains("workflow_state: doing\n"));

        let reviewed = render_card_state(&bound, "T-001.md", &workflow, SHA256, "review")
            .expect("bind card to review");
        let binding = parse_card_binding(&reviewed, "T-001.md")
            .expect("parse binding")
            .expect("managed card");
        assert_eq!(binding.workflow_state, "review");
        assert!(reviewed.contains("status: in_progress # legacy projection\n"));
        assert!(
            validate_card_markdown(&reviewed, "T-001.md", &workflow, SHA256)
                .expect("validate card")
                .is_some_and(|state| state.id == "review")
        );
    }

    #[test]
    fn preserves_crlf_when_binding_a_card() {
        let workflow = workflow();
        let crlf_card = CARD.replace('\n', "\r\n");
        let bound = render_card_state(&crlf_card, "T-001.md", &workflow, SHA256, "doing")
            .expect("bind CRLF card");
        assert!(bound.contains("status: in_progress # legacy projection\r\n"));
        assert!(bound.contains("workflow_state: doing\r\n"));
        assert!(!bound.replace("\r\n", "").contains('\n'));
        assert!(bound.ends_with("# Card body\r\nKeep this body.\r\n"));
    }

    #[test]
    fn rejects_duplicate_frontmatter_keys_partial_bindings_and_status_mismatch() {
        let duplicate = CARD.replace(
            "status: ready # legacy projection\n",
            "status: ready\nstatus: done\n",
        );
        assert!(parse_card_binding(&duplicate, "T-001.md")
            .expect_err("duplicate key")
            .to_string()
            .contains("duplicate frontmatter key"));

        let workflow = workflow();
        let partial = CARD.replace(
            "status: ready # legacy projection\n",
            "status: ready\nworkflow_state: queue\n",
        );
        assert!(
            render_card_state(&partial, "T-001.md", &workflow, SHA256, "queue")
                .expect_err("partial binding")
                .to_string()
                .contains("partial workflow binding")
        );

        let bound =
            render_card_state(CARD, "T-001.md", &workflow, SHA256, "doing").expect("bind card");
        let inconsistent = bound.replace("status: in_progress", "status: ready");
        assert!(
            validate_card_markdown(&inconsistent, "T-001.md", &workflow, SHA256)
                .expect_err("inconsistent status")
                .to_string()
                .contains("does not match workflow state")
        );
    }

    #[test]
    fn rejects_stale_workflow_identity_and_hash() {
        let workflow = workflow();
        let bound =
            render_card_state(CARD, "T-001.md", &workflow, SHA256, "queue").expect("bind card");
        let wrong_hash = "f".repeat(64);
        assert!(
            validate_card_markdown(&bound, "T-001.md", &workflow, &wrong_hash)
                .expect_err("stale hash")
                .to_string()
                .contains("workflow_sha256")
        );
    }

    #[test]
    fn resolves_dependencies_across_plans_and_archive_and_rejects_missing_or_ambiguous_ids() {
        let owner = task_card("T-100", "in_progress", "roadmap", "docs/tasks/T-100.md");
        let active = task_card("T-101", "done", "security", "docs/security/T-101.md");
        let archived = task_card("T-102", "blocked", "roadmap", "docs/archive/tasks/T-102.md");
        let facts = resolve_dependency_facts(
            &["T-101".to_string(), "T-102".to_string()],
            &[owner.clone(), active.clone()],
            std::slice::from_ref(&archived),
        )
        .expect("resolve cross-plan dependencies");
        assert_eq!(facts.unresolved, Vec::<String>::new());
        assert_eq!(facts.incomplete, vec!["T-102"]);

        assert_eq!(
            resolve_dependency_facts(&["T-404".to_string()], std::slice::from_ref(&owner), &[],)
                .expect_err("missing dependency"),
            DependencyResolutionError::Missing("T-404".to_string())
        );
        assert!(matches!(
            resolve_dependency_facts(
                &["T-101".to_string()],
                std::slice::from_ref(&active),
                std::slice::from_ref(&active),
            ),
            Err(DependencyResolutionError::Ambiguous { .. })
        ));
    }
}
