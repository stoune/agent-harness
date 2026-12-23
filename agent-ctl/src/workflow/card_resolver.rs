use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::parse_card_workflow_config;
use crate::git;

use super::card_graph::CardWorkflow;

const CARD_WORKFLOW_LOCK_PATH: &str = ".github/card-workflow.lock";

#[derive(Debug)]
pub enum CardWorkflowResolveError {
    NotRepository(PathBuf),
    Config(String),
    PartialConfiguration(&'static str),
    InvalidDefinitionPath(String),
    DefinitionOutsideRepository(PathBuf),
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    InvalidDefinition {
        path: PathBuf,
        message: String,
    },
    InvalidLock {
        path: PathBuf,
        message: String,
    },
    UnsupportedLockVersion(u32),
    UnsupportedLockSchema(u32),
    LockMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
}

impl fmt::Display for CardWorkflowResolveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRepository(path) => {
                write!(formatter, "{} is not inside a Git worktree", path.display())
            }
            Self::Config(message) => {
                write!(formatter, "invalid card workflow configuration: {message}")
            }
            Self::PartialConfiguration(reason) => {
                write!(formatter, "incomplete card workflow configuration: {reason}")
            }
            Self::InvalidDefinitionPath(path) => write!(
                formatter,
                "card workflow definition path must be relative to the repository: {path:?}"
            ),
            Self::DefinitionOutsideRepository(path) => write!(
                formatter,
                "card workflow definition resolves outside the repository: {}",
                path.display()
            ),
            Self::Read { path, source } => {
                write!(formatter, "cannot read {}: {source}", path.display())
            }
            Self::InvalidDefinition { path, message } => {
                write!(
                    formatter,
                    "invalid card workflow definition {}: {message}",
                    path.display()
                )
            }
            Self::InvalidLock { path, message } => {
                write!(formatter, "invalid card workflow lock {}: {message}", path.display())
            }
            Self::UnsupportedLockVersion(version) => {
                write!(formatter, "unsupported card workflow lock version {version}; expected 1")
            }
            Self::UnsupportedLockSchema(version) => {
                write!(
                    formatter,
                    "unsupported locked card workflow schema {version}; expected 2"
                )
            }
            Self::LockMismatch {
                field,
                expected,
                actual,
            } => write!(
                formatter,
                "card workflow lock mismatch for {field}: lock has {expected:?}, definition has {actual:?}"
            ),
        }
    }
}

impl Error for CardWorkflowResolveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CardWorkflowLock {
    lock_version: u32,
    schema_version: u32,
    workflow_id: String,
    revision: String,
    definition_sha256: String,
}

#[derive(Debug)]
pub struct ResolvedCardWorkflow {
    pub repo_root: PathBuf,
    pub definition_path: PathBuf,
    pub relative_definition_path: String,
    pub workflow_id: String,
    pub revision: String,
    pub definition_sha256: String,
    pub workflow: CardWorkflow,
}

impl ResolvedCardWorkflow {
    pub fn from_worktree(start: &Path) -> Result<Option<Self>, CardWorkflowResolveError> {
        let repo_root = git::resolve_repo_root(start);
        if !repo_root.join(".git").exists() {
            return Err(CardWorkflowResolveError::NotRepository(start.to_path_buf()));
        }
        let repo_root =
            fs::canonicalize(&repo_root).unwrap_or_else(|_| git::strip_verbatim_prefix(&repo_root));
        let config_path = repo_root.join(".github").join("harness.toml");
        let lock_path = repo_root.join(CARD_WORKFLOW_LOCK_PATH);

        let config_metadata = metadata_if_exists(&config_path).map_err(|source| {
            CardWorkflowResolveError::Config(format!("{}: {source}", config_path.display()))
        })?;
        let lock_metadata =
            metadata_if_exists(&lock_path).map_err(|source| CardWorkflowResolveError::Read {
                path: lock_path.clone(),
                source,
            })?;
        let config_text = if let Some(metadata) = config_metadata {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(CardWorkflowResolveError::Config(
                    ".github/harness.toml must be a regular file, not a symlink".to_string(),
                ));
            }
            let canonical_config = fs::canonicalize(&config_path).map_err(|source| {
                CardWorkflowResolveError::Config(format!(
                    "cannot resolve {}: {source}",
                    config_path.display()
                ))
            })?;
            if !canonical_config.starts_with(&repo_root) {
                return Err(CardWorkflowResolveError::Config(format!(
                    "{} resolves outside the repository",
                    config_path.display()
                )));
            }
            let config_bytes = fs::read(&canonical_config).map_err(|source| {
                CardWorkflowResolveError::Config(format!(
                    "cannot read {}: {source}",
                    canonical_config.display()
                ))
            })?;
            Some(String::from_utf8(config_bytes).map_err(|source| {
                CardWorkflowResolveError::Config(format!(
                    "{} is not UTF-8: {source}",
                    canonical_config.display()
                ))
            })?)
        } else {
            None
        };
        if let Some(metadata) = lock_metadata.as_ref() {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err(CardWorkflowResolveError::InvalidLock {
                    path: lock_path.clone(),
                    message: "lock must be a regular file, not a symlink".to_string(),
                });
            }
        }

        let card_workflow_config = config_text
            .as_deref()
            .map(parse_card_workflow_config)
            .transpose()
            .map_err(CardWorkflowResolveError::Config)?
            .flatten();
        let Some(card_workflow_config) = card_workflow_config else {
            return if lock_metadata.is_some() {
                Err(CardWorkflowResolveError::PartialConfiguration(
                    "card workflow lock exists but [card_workflow] is not configured",
                ))
            } else {
                Ok(None)
            };
        };
        if lock_metadata.is_none() {
            return Err(CardWorkflowResolveError::PartialConfiguration(
                "[card_workflow] is configured but .github/card-workflow.lock is missing",
            ));
        }

        let relative = Path::new(&card_workflow_config.definition);
        if !is_safe_relative_path(relative) {
            return Err(CardWorkflowResolveError::InvalidDefinitionPath(
                card_workflow_config.definition,
            ));
        }
        let unresolved_path = repo_root.join(relative);
        let definition_path = fs::canonicalize(&unresolved_path).map_err(|source| {
            CardWorkflowResolveError::Read {
                path: unresolved_path.clone(),
                source,
            }
        })?;
        if !definition_path.starts_with(&repo_root) {
            return Err(CardWorkflowResolveError::DefinitionOutsideRepository(
                definition_path,
            ));
        }
        let definition_bytes =
            fs::read(&definition_path).map_err(|source| CardWorkflowResolveError::Read {
                path: definition_path.clone(),
                source,
            })?;
        let definition_text = std::str::from_utf8(&definition_bytes).map_err(|error| {
            CardWorkflowResolveError::InvalidDefinition {
                path: definition_path.clone(),
                message: format!("definition is not UTF-8: {error}"),
            }
        })?;
        let workflow = CardWorkflow::validate(definition_text).map_err(|error| {
            CardWorkflowResolveError::InvalidDefinition {
                path: definition_path.clone(),
                message: error.to_string(),
            }
        })?;
        let definition_sha256 = format!("{:x}", Sha256::digest(&definition_bytes));

        let lock_bytes = fs::read(&lock_path).map_err(|source| CardWorkflowResolveError::Read {
            path: lock_path.clone(),
            source,
        })?;
        let lock_text = std::str::from_utf8(&lock_bytes).map_err(|error| {
            CardWorkflowResolveError::InvalidLock {
                path: lock_path.clone(),
                message: format!("lock is not UTF-8: {error}"),
            }
        })?;
        let lock: CardWorkflowLock =
            toml::from_str(lock_text).map_err(|error| CardWorkflowResolveError::InvalidLock {
                path: lock_path.clone(),
                message: error.to_string(),
            })?;
        if lock.lock_version != 1 {
            return Err(CardWorkflowResolveError::UnsupportedLockVersion(
                lock.lock_version,
            ));
        }
        if lock.schema_version != 2 {
            return Err(CardWorkflowResolveError::UnsupportedLockSchema(
                lock.schema_version,
            ));
        }
        check_lock_field("workflow_id", &lock.workflow_id, &workflow.id)?;
        check_lock_field("revision", &lock.revision, &workflow.revision)?;
        check_lock_field(
            "definition_sha256",
            &lock.definition_sha256,
            &definition_sha256,
        )?;

        Ok(Some(Self {
            repo_root: repo_root.clone(),
            relative_definition_path: relative_path(&repo_root, &definition_path),
            definition_path,
            workflow_id: workflow.id.clone(),
            revision: workflow.revision.clone(),
            definition_sha256,
            workflow,
        }))
    }
}

fn metadata_if_exists(path: &Path) -> Result<Option<std::fs::Metadata>, std::io::Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn check_lock_field(
    field: &'static str,
    expected: &str,
    actual: &str,
) -> Result<(), CardWorkflowResolveError> {
    if expected == actual {
        Ok(())
    } else {
        Err(CardWorkflowResolveError::LockMismatch {
            field,
            expected: expected.to_string(),
            actual: actual.to_string(),
        })
    }
}

fn is_safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .expect("resolved card workflow definition is inside the repository")
        .components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
    const CARD_GRAPH: &str = include_str!("../../../docs/workflows/cards-v1.toml");

    struct TestRepo(PathBuf);

    impl TestRepo {
        fn new() -> Self {
            loop {
                let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "agent-ctl-card-workflow-resolver-{}-{id}",
                    std::process::id()
                ));
                match fs::create_dir(&path) {
                    Ok(()) => {
                        fs::create_dir(path.join(".git")).expect("create Git marker");
                        fs::create_dir(path.join(".github"))
                            .expect("create GitHub config directory");
                        fs::create_dir_all(path.join("docs/workflows"))
                            .expect("create workflow directory");
                        return Self(path);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("cannot create test repo: {error}"),
                }
            }
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn write_card_configuration(&self) -> Vec<u8> {
            let bytes = CARD_GRAPH.as_bytes().to_vec();
            fs::write(self.path().join("docs/workflows/cards.toml"), &bytes)
                .expect("write card graph");
            fs::write(
                self.path().join(".github/harness.toml"),
                "[card_workflow]\ndefinition = \"docs/workflows/cards.toml\"\n",
            )
            .expect("write card-only configuration");
            let lock = CardWorkflowLock {
                lock_version: 1,
                schema_version: 2,
                workflow_id: "delivery".to_string(),
                revision: "1".to_string(),
                definition_sha256: format!("{:x}", Sha256::digest(&bytes)),
            };
            fs::write(
                self.path().join(CARD_WORKFLOW_LOCK_PATH),
                toml::to_string(&lock).expect("serialize card lock"),
            )
            .expect("write card lock");
            bytes
        }
    }

    impl Drop for TestRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn card_workflow_is_optional_and_resolves_without_a_process_workflow() {
        let repo = TestRepo::new();
        assert!(ResolvedCardWorkflow::from_worktree(repo.path())
            .expect("no workflow configured")
            .is_none());

        repo.write_card_configuration();
        let resolved = ResolvedCardWorkflow::from_worktree(repo.path())
            .expect("resolve card-only workflow")
            .expect("configured card graph");
        assert_eq!(resolved.workflow_id, "delivery");
        assert_eq!(resolved.revision, "1");
        assert_eq!(
            resolved.relative_definition_path,
            "docs/workflows/cards.toml"
        );
        assert_eq!(resolved.workflow.initial, "queue");
    }

    #[test]
    fn card_workflow_resolves_alongside_an_independent_process_workflow() {
        let repo = TestRepo::new();
        let card_bytes = repo.write_card_configuration();
        let process_bytes = include_str!("../../../docs/workflows/lite.toml").as_bytes();
        fs::write(repo.path().join("docs/workflows/lite.toml"), process_bytes)
            .expect("write process definition");
        fs::write(
            repo.path().join(".github/harness.toml"),
            "[workflow]\nprocess_definition = \"docs/workflows/lite.toml\"\n",
        )
        .expect("write process-only configuration");
        fs::write(
            repo.path().join(".github/workflow.lock"),
            format!(
                "lock_version = 1\nschema_version = 1\nworkflow_id = \"lite\"\nrevision = \"1\"\ndefinition_sha256 = \"{:x}\"\n",
                Sha256::digest(process_bytes)
            ),
        )
        .expect("write process lock");
        fs::remove_file(repo.path().join(CARD_WORKFLOW_LOCK_PATH))
            .expect("remove card lock for process-only configuration");
        assert!(ResolvedCardWorkflow::from_worktree(repo.path())
            .expect("resolve process-only configuration")
            .is_none());

        let card_lock = CardWorkflowLock {
            lock_version: 1,
            schema_version: 2,
            workflow_id: "delivery".to_string(),
            revision: "1".to_string(),
            definition_sha256: format!("{:x}", Sha256::digest(&card_bytes)),
        };
        fs::write(
            repo.path().join(CARD_WORKFLOW_LOCK_PATH),
            toml::to_string(&card_lock).expect("serialize card lock"),
        )
        .expect("restore card lock");
        fs::write(
            repo.path().join(".github/harness.toml"),
            "[workflow]\nprocess_definition = \"docs/workflows/lite.toml\"\n\n[card_workflow]\ndefinition = \"docs/workflows/cards.toml\"\n",
        )
        .expect("write combined configuration");
        assert!(
            super::super::resolver::ResolvedWorkflow::from_worktree(repo.path())
                .expect("resolve independent process workflow")
                .is_some()
        );
        let card = ResolvedCardWorkflow::from_worktree(repo.path())
            .expect("resolve independent card workflow")
            .expect("configured card graph");
        assert_eq!(
            card.definition_sha256,
            format!("{:x}", Sha256::digest(card_bytes))
        );
    }

    #[test]
    fn resolvers_ignore_invalid_configuration_in_the_other_workflow_section() {
        let repo = TestRepo::new();
        repo.write_card_configuration();
        let process_bytes = include_str!("../../../docs/workflows/lite.toml").as_bytes();
        fs::write(repo.path().join("docs/workflows/lite.toml"), process_bytes)
            .expect("write process definition");
        fs::write(
            repo.path().join(".github/workflow.lock"),
            format!(
                "lock_version = 1\nschema_version = 1\nworkflow_id = \"lite\"\nrevision = \"1\"\ndefinition_sha256 = \"{:x}\"\n",
                Sha256::digest(process_bytes)
            ),
        )
        .expect("write process lock");

        fs::write(
            repo.path().join(".github/harness.toml"),
            "[workflow]\nprocess_definition = \"docs/workflows/lite.toml\"\n\n[card_workflow]\ndefinition = \"docs/workflows/cards.toml\"\ndefnition = \"typo\"\n",
        )
        .expect("write invalid card selector");
        assert!(
            super::super::resolver::ResolvedWorkflow::from_worktree(repo.path())
                .expect("process selection ignores card selector errors")
                .is_some()
        );
        assert!(matches!(
            ResolvedCardWorkflow::from_worktree(repo.path()),
            Err(CardWorkflowResolveError::Config(_))
        ));

        fs::write(
            repo.path().join(".github/harness.toml"),
            "[workflow]\nprocess_definition = \"docs/workflows/lite.toml\"\nprocess_defnition = \"typo\"\n\n[card_workflow]\ndefinition = \"docs/workflows/cards.toml\"\n",
        )
        .expect("write invalid process selector");
        assert!(ResolvedCardWorkflow::from_worktree(repo.path())
            .expect("card selection ignores process selector errors")
            .is_some());
        assert!(super::super::resolver::ResolvedWorkflow::from_worktree(repo.path()).is_err());
    }

    #[test]
    fn rejects_partial_card_configuration_and_lock_pairs() {
        let repo = TestRepo::new();
        fs::write(
            repo.path().join(".github/harness.toml"),
            "[card_workflow]\ndefinition = \"docs/workflows/cards.toml\"\n",
        )
        .expect("write partial configuration");
        assert!(matches!(
            ResolvedCardWorkflow::from_worktree(repo.path()),
            Err(CardWorkflowResolveError::PartialConfiguration(_))
        ));

        fs::remove_file(repo.path().join(".github/harness.toml"))
            .expect("remove card configuration");
        fs::write(
            repo.path().join(CARD_WORKFLOW_LOCK_PATH),
            "lock_version = 1\n",
        )
        .expect("write orphan card lock");
        assert!(matches!(
            ResolvedCardWorkflow::from_worktree(repo.path()),
            Err(CardWorkflowResolveError::PartialConfiguration(_))
        ));
    }

    #[test]
    fn rejects_card_definition_path_escapes_and_stale_hashes() {
        let repo = TestRepo::new();
        repo.write_card_configuration();
        let config_path = repo.path().join(".github/harness.toml");
        fs::write(
            &config_path,
            "[card_workflow]\ndefinition = \"../outside.toml\"\n",
        )
        .expect("write escaping path");
        assert!(matches!(
            ResolvedCardWorkflow::from_worktree(repo.path()),
            Err(CardWorkflowResolveError::InvalidDefinitionPath(_))
        ));

        fs::write(
            repo.path().join("docs/workflows/cards.toml"),
            CARD_GRAPH.replacen("schema_version = 2", "schema_version = 1", 1),
        )
        .expect("write unsupported card schema");
        fs::write(
            &config_path,
            "[card_workflow]\ndefinition = \"docs/workflows/cards.toml\"\n",
        )
        .expect("restore card definition path");
        assert!(matches!(
            ResolvedCardWorkflow::from_worktree(repo.path()),
            Err(CardWorkflowResolveError::InvalidDefinition { .. })
        ));

        fs::write(
            repo.path().join("docs/workflows/cards.toml"),
            format!("{CARD_GRAPH}\n# changed"),
        )
        .expect("change card graph bytes");
        assert!(matches!(
            ResolvedCardWorkflow::from_worktree(repo.path()),
            Err(CardWorkflowResolveError::LockMismatch {
                field: "definition_sha256",
                ..
            })
        ));
    }
}
