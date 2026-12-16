use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::HarnessConfig;
use crate::git;

use super::graph::Workflow;

const WORKFLOW_LOCK_PATH: &str = ".github/workflow.lock";

#[derive(Debug)]
pub enum ResolveError {
    NotRepository(PathBuf),
    Config(String),
    ConfigOutsideRepository(PathBuf),
    PartialConfiguration(&'static str),
    InvalidDefinitionPath(String),
    DefinitionOutsideRepository(PathBuf),
    ReadDefinition {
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
    ReadLock {
        path: PathBuf,
        source: std::io::Error,
    },
    UnsupportedLockVersion(u32),
    UnsupportedLockSchema(u32),
    LockMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
}

impl fmt::Display for ResolveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRepository(path) => {
                write!(formatter, "{} is not inside a Git worktree", path.display())
            }
            Self::Config(message) => write!(formatter, "invalid workflow configuration: {message}"),
            Self::ConfigOutsideRepository(path) => write!(
                formatter,
                "workflow configuration resolves outside the repository: {}",
                path.display()
            ),
            Self::PartialConfiguration(reason) => {
                write!(formatter, "incomplete workflow configuration: {reason}")
            }
            Self::InvalidDefinitionPath(path) => write!(
                formatter,
                "workflow definition path must be a relative path inside the repository: {path:?}"
            ),
            Self::DefinitionOutsideRepository(path) => write!(
                formatter,
                "workflow definition resolves outside the repository: {}",
                path.display()
            ),
            Self::ReadDefinition { path, source } => {
                write!(formatter, "cannot read workflow definition {}: {source}", path.display())
            }
            Self::InvalidDefinition { path, message } => {
                write!(formatter, "invalid workflow definition {}: {message}", path.display())
            }
            Self::InvalidLock { path, message } => {
                write!(formatter, "invalid workflow lock {}: {message}", path.display())
            }
            Self::ReadLock { path, source } => {
                write!(formatter, "cannot read workflow lock {}: {source}", path.display())
            }
            Self::UnsupportedLockVersion(version) => {
                write!(formatter, "unsupported workflow lock version {version}; expected 1")
            }
            Self::UnsupportedLockSchema(version) => {
                write!(formatter, "unsupported locked workflow schema {version}; expected 1")
            }
            Self::LockMismatch {
                field,
                expected,
                actual,
            } => write!(
                formatter,
                "workflow lock mismatch for {field}: lock has {expected:?}, definition has {actual:?}"
            ),
        }
    }
}

impl Error for ResolveError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ReadDefinition { source, .. } | Self::ReadLock { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WorkflowLock {
    lock_version: u32,
    schema_version: u32,
    workflow_id: String,
    revision: String,
    definition_sha256: String,
}

#[derive(Debug)]
pub struct ResolvedWorkflow {
    pub repo_root: PathBuf,
    pub definition_path: PathBuf,
    pub relative_definition_path: String,
    pub workflow_id: String,
    pub revision: String,
    pub definition_sha256: String,
    workflow: Workflow,
}

impl ResolvedWorkflow {
    pub fn from_worktree(start: &Path) -> Result<Option<Self>, ResolveError> {
        let repo_root = git::resolve_repo_root(start);
        if !repo_root.join(".git").exists() {
            return Err(ResolveError::NotRepository(start.to_path_buf()));
        }
        let repo_root =
            fs::canonicalize(&repo_root).unwrap_or_else(|_| git::strip_verbatim_prefix(&repo_root));

        let config_path = repo_root.join(".github").join("harness.toml");
        let lock_path = repo_root.join(WORKFLOW_LOCK_PATH);
        let config_metadata = match fs::symlink_metadata(&config_path) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => return Err(ResolveError::Config(source.to_string())),
        };
        let lock_metadata = match fs::symlink_metadata(&lock_path) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(ResolveError::ReadLock {
                    path: lock_path.clone(),
                    source,
                })
            }
        };
        let config_exists = config_metadata.is_some();
        let lock_exists = lock_metadata.is_some();

        if !config_exists {
            return if lock_exists {
                Err(ResolveError::PartialConfiguration(
                    "workflow lock exists but .github/harness.toml is missing",
                ))
            } else {
                Ok(None)
            };
        }

        let canonical_config = fs::canonicalize(&config_path)
            .map_err(|source| ResolveError::Config(source.to_string()))?;
        if !canonical_config.starts_with(&repo_root) {
            return Err(ResolveError::ConfigOutsideRepository(canonical_config));
        }
        let metadata = config_metadata.expect("configuration existence was checked");
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(ResolveError::Config(
                ".github/harness.toml must be a regular file, not a symlink".to_string(),
            ));
        }
        let config_bytes = fs::read(&canonical_config)
            .map_err(|source| ResolveError::Config(source.to_string()))?;
        let config_text = std::str::from_utf8(&config_bytes)
            .map_err(|source| ResolveError::Config(source.to_string()))?;
        let config: HarnessConfig = toml::from_str(config_text)
            .map_err(|source| ResolveError::Config(source.to_string()))?;
        let Some(workflow_config) = config.workflow else {
            return if lock_exists {
                Err(ResolveError::PartialConfiguration(
                    "workflow lock exists but [workflow] is not configured",
                ))
            } else {
                Ok(None)
            };
        };
        if !lock_exists {
            return Err(ResolveError::PartialConfiguration(
                "[workflow] is configured but .github/workflow.lock is missing; run the explicit workflow migration",
            ));
        }
        let lock_metadata = lock_metadata.expect("lock existence was checked");
        if lock_metadata.file_type().is_symlink() || !lock_metadata.is_file() {
            return Err(ResolveError::InvalidLock {
                path: lock_path.clone(),
                message: "workflow lock must be a regular file, not a symlink".to_string(),
            });
        }

        let relative = Path::new(&workflow_config.process_definition);
        if !is_safe_relative_path(relative) {
            return Err(ResolveError::InvalidDefinitionPath(
                workflow_config.process_definition,
            ));
        }
        let unresolved_path = repo_root.join(relative);
        let definition_path =
            fs::canonicalize(&unresolved_path).map_err(|source| ResolveError::ReadDefinition {
                path: unresolved_path.clone(),
                source,
            })?;
        if !definition_path.starts_with(&repo_root) {
            return Err(ResolveError::DefinitionOutsideRepository(definition_path));
        }
        let definition_bytes =
            fs::read(&definition_path).map_err(|source| ResolveError::ReadDefinition {
                path: definition_path.clone(),
                source,
            })?;
        let definition_text = std::str::from_utf8(&definition_bytes).map_err(|error| {
            ResolveError::InvalidDefinition {
                path: definition_path.clone(),
                message: format!("definition is not UTF-8: {error}"),
            }
        })?;
        let workflow = Workflow::validate(definition_text).map_err(|error| {
            ResolveError::InvalidDefinition {
                path: definition_path.clone(),
                message: error.to_string(),
            }
        })?;
        let definition_sha256 = format!("{:x}", Sha256::digest(&definition_bytes));

        let lock_bytes = fs::read(&lock_path).map_err(|source| ResolveError::ReadLock {
            path: lock_path.clone(),
            source,
        })?;
        let lock_text =
            std::str::from_utf8(&lock_bytes).map_err(|error| ResolveError::InvalidLock {
                path: lock_path.clone(),
                message: format!("lock is not UTF-8: {error}"),
            })?;
        let lock: WorkflowLock =
            toml::from_str(lock_text).map_err(|error| ResolveError::InvalidLock {
                path: lock_path.clone(),
                message: error.to_string(),
            })?;
        if lock.lock_version != 1 {
            return Err(ResolveError::UnsupportedLockVersion(lock.lock_version));
        }
        if lock.schema_version != 1 {
            return Err(ResolveError::UnsupportedLockSchema(lock.schema_version));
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
            definition_path: definition_path.clone(),
            relative_definition_path: relative_path(&repo_root, &definition_path),
            workflow_id: workflow.id.clone(),
            revision: workflow.revision.clone(),
            definition_sha256,
            workflow,
        }))
    }

    pub fn allowed_targets(&self, current: &str) -> Result<Vec<&str>, String> {
        self.workflow
            .allowed_targets(current)
            .map_err(|error| error.to_string())
    }
}

fn check_lock_field(field: &'static str, expected: &str, actual: &str) -> Result<(), ResolveError> {
    if expected == actual {
        Ok(())
    } else {
        Err(ResolveError::LockMismatch {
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
        .expect("resolved workflow definition is inside the repository")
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

    struct TestRepo(PathBuf);

    impl TestRepo {
        fn new() -> Self {
            loop {
                let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir().join(format!(
                    "agent-ctl-workflow-resolver-{}-{id}",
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

        fn write_config(&self, definition: &str) {
            fs::write(
                self.path().join(".github/harness.toml"),
                format!("[workflow]\nprocess_definition = {definition:?}\n"),
            )
            .expect("write config");
        }

        fn write_valid_definition(&self) -> Vec<u8> {
            let bytes = br#"
schema_version = 1
id = "test-flow"
revision = "1"
initial = "queue"
[[states]]
id = "queue"
label = "Queue"
category = "pending"
[[states]]
id = "done"
label = "Done"
category = "done"
[[transitions]]
from = "queue"
to = "done"
"#
            .to_vec();
            fs::write(self.path().join("docs/workflows/process.toml"), &bytes)
                .expect("write definition");
            bytes
        }

        fn write_lock(&self, definition: &[u8]) {
            let lock = WorkflowLock {
                lock_version: 1,
                schema_version: 1,
                workflow_id: "test-flow".to_string(),
                revision: "1".to_string(),
                definition_sha256: format!("{:x}", Sha256::digest(definition)),
            };
            fs::write(
                self.path().join(WORKFLOW_LOCK_PATH),
                toml::to_string(&lock).expect("serialize lock"),
            )
            .expect("write lock");
        }

        fn write_dummy_lock(&self) {
            fs::write(
                self.path().join(WORKFLOW_LOCK_PATH),
                "lock_version = 1\nschema_version = 1\nworkflow_id = \"test-flow\"\nrevision = \"1\"\ndefinition_sha256 = \"unused\"\n",
            )
            .expect("write dummy lock");
        }
    }

    impl Drop for TestRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn absent_selection_keeps_legacy_mode_and_ignores_candidates() {
        let repo = TestRepo::new();
        repo.write_valid_definition();

        assert!(ResolvedWorkflow::from_worktree(&repo.path().join("docs"))
            .expect("resolve legacy mode")
            .is_none());
    }

    #[test]
    fn configured_workflow_requires_a_lock() {
        let repo = TestRepo::new();
        repo.write_config("docs/workflows/process.toml");

        assert!(matches!(
            ResolvedWorkflow::from_worktree(repo.path()),
            Err(ResolveError::PartialConfiguration(_))
        ));
    }

    #[test]
    fn rejects_invalid_workflow_configuration_without_falling_back() {
        let repo = TestRepo::new();
        fs::write(
            repo.path().join(".github/harness.toml"),
            "[workflow]\nunknown = \"docs/workflows/process.toml\"\n",
        )
        .expect("write invalid config");
        repo.write_dummy_lock();

        assert!(matches!(
            ResolvedWorkflow::from_worktree(repo.path()),
            Err(ResolveError::Config(_))
        ));
    }

    #[test]
    fn rejects_lock_without_configuration() {
        let repo = TestRepo::new();
        fs::write(repo.path().join(WORKFLOW_LOCK_PATH), "lock_version = 1\n")
            .expect("write partial lock");

        assert!(matches!(
            ResolvedWorkflow::from_worktree(repo.path()),
            Err(ResolveError::PartialConfiguration(_))
        ));
    }

    #[test]
    fn resolves_valid_selection_from_nested_path_with_provenance() {
        let repo = TestRepo::new();
        let bytes = repo.write_valid_definition();
        repo.write_config("docs/workflows/process.toml");
        repo.write_lock(&bytes);

        let resolved = ResolvedWorkflow::from_worktree(&repo.path().join("docs/workflows"))
            .expect("resolve valid workflow")
            .expect("configured workflow");
        assert_eq!(resolved.workflow_id, "test-flow");
        assert_eq!(resolved.revision, "1");
        assert_eq!(
            resolved.relative_definition_path,
            "docs/workflows/process.toml"
        );
        assert_eq!(
            resolved.allowed_targets("queue").expect("allowed target"),
            vec!["done"]
        );
    }

    #[test]
    fn rejects_mismatched_definition_hash() {
        let repo = TestRepo::new();
        let bytes = repo.write_valid_definition();
        repo.write_config("docs/workflows/process.toml");
        repo.write_lock(&bytes);
        fs::write(
            repo.path().join("docs/workflows/process.toml"),
            [bytes.as_slice(), b"# changed\n"].concat(),
        )
        .expect("change definition bytes");

        assert!(matches!(
            ResolvedWorkflow::from_worktree(repo.path()),
            Err(ResolveError::LockMismatch {
                field: "definition_sha256",
                ..
            })
        ));
    }

    #[test]
    fn rejects_mismatched_workflow_identity() {
        let repo = TestRepo::new();
        let bytes = repo.write_valid_definition();
        repo.write_config("docs/workflows/process.toml");
        repo.write_lock(&bytes);
        let lock_path = repo.path().join(WORKFLOW_LOCK_PATH);
        let lock_text = fs::read_to_string(&lock_path).expect("read lock");
        let mut lock: WorkflowLock = toml::from_str(&lock_text).expect("parse lock");
        lock.workflow_id = "other-flow".to_string();
        fs::write(
            lock_path,
            toml::to_string(&lock).expect("serialize changed lock"),
        )
        .expect("change workflow identity");

        assert!(matches!(
            ResolvedWorkflow::from_worktree(repo.path()),
            Err(ResolveError::LockMismatch {
                field: "workflow_id",
                ..
            })
        ));
    }

    #[test]
    fn rejects_paths_outside_repository_and_parent_components() {
        let repo = TestRepo::new();
        let outside = repo.path().parent().expect("parent").join("outside.toml");
        repo.write_config(outside.to_str().expect("UTF-8 path"));
        repo.write_dummy_lock();
        assert!(matches!(
            ResolvedWorkflow::from_worktree(repo.path()),
            Err(ResolveError::InvalidDefinitionPath(_))
        ));

        repo.write_config("../outside.toml");
        repo.write_dummy_lock();
        assert!(matches!(
            ResolvedWorkflow::from_worktree(repo.path()),
            Err(ResolveError::InvalidDefinitionPath(_))
        ));
    }
}
