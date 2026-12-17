use super::super::write::{ExpectedRevision, Revision, WriteCoordinator, WriteError};
use atomicwrites::{AllowOverwrite, AtomicFile};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const JOURNAL_SCHEMA_VERSION: u32 = 1;
const ACTIVE_MARKER: &str = "active-migration";
static JOURNAL_TEMP_NONCE: AtomicU64 = AtomicU64::new(1);
static MARKER_TEMP_NONCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct FileChange {
    pub path: PathBuf,
    pub after: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum JournalStatus {
    Prepared,
    Applying,
    Restoring,
    Complete,
    Restored,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct JournalDocument {
    schema_version: u32,
    operation_id: String,
    worktree: String,
    intent: String,
    status: JournalStatus,
    files: Vec<JournalFile>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct JournalFile {
    path: String,
    before: Vec<u8>,
    after: Vec<u8>,
}

#[derive(Debug)]
pub enum JournalError {
    InvalidOperationId(String),
    InvalidPath(PathBuf),
    DuplicatePath(PathBuf),
    UnsafeTarget(PathBuf),
    ActiveOperation(String),
    MissingOperation(String),
    InvalidJournal(String),
    WorktreeMismatch {
        expected: String,
        actual: String,
    },
    Conflict {
        path: PathBuf,
    },
    InvalidState {
        operation: String,
        status: String,
    },
    Io {
        action: String,
        path: PathBuf,
        source: io::Error,
    },
    Serialization(String),
    Write(WriteError),
}

impl fmt::Display for JournalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOperationId(id) => write!(formatter, "invalid migration operation id {id:?}"),
            Self::InvalidPath(path) => write!(formatter, "migration path must be a safe repository-relative path: {}", path.display()),
            Self::DuplicatePath(path) => write!(formatter, "migration lists {} more than once", path.display()),
            Self::UnsafeTarget(path) => write!(formatter, "migration target is not a regular file: {}", path.display()),
            Self::ActiveOperation(id) => write!(formatter, "migration {id:?} is already active; recover it before starting another"),
            Self::MissingOperation(id) => write!(formatter, "migration journal {id:?} does not exist"),
            Self::InvalidJournal(message) => write!(formatter, "invalid migration journal: {message}"),
            Self::WorktreeMismatch { expected, actual } => write!(formatter, "migration belongs to worktree {expected:?}, not {actual:?}"),
            Self::Conflict { path } => write!(formatter, "migration recovery stopped because {} matches neither its original nor prepared bytes", path.display()),
            Self::InvalidState { operation, status } => write!(formatter, "migration {operation:?} cannot perform this action from state {status}"),
            Self::Io { action, path, source } => write!(formatter, "{action} {}: {source}", path.display()),
            Self::Serialization(message) => write!(formatter, "cannot encode migration journal: {message}"),
            Self::Write(error) => write!(formatter, "{error}"),
        }
    }
}

impl Error for JournalError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Write(error) => Some(error),
            _ => None,
        }
    }
}

pub struct MigrationJournal {
    repo_root: PathBuf,
    coordinator: WriteCoordinator,
    journal_path: PathBuf,
    marker_path: PathBuf,
    document: JournalDocument,
}

impl MigrationJournal {
    pub fn prepare(
        repo_root: &Path,
        operation_id: &str,
        intent: &str,
        changes: Vec<FileChange>,
    ) -> Result<Self, JournalError> {
        validate_operation_id(operation_id)?;
        if intent.trim().is_empty() {
            return Err(JournalError::InvalidJournal(
                "migration intent must not be empty".to_string(),
            ));
        }
        let repo_root = canonical_root(repo_root)?;
        let coordinator = WriteCoordinator::for_repo(&repo_root).map_err(JournalError::Write)?;
        let _guard = coordinator.acquire_lock().map_err(JournalError::Write)?;
        let journal_root = migration_root(&coordinator);
        fs::create_dir_all(&journal_root).map_err(|source| JournalError::Io {
            action: "cannot create migration journal directory".into(),
            path: journal_root.clone(),
            source,
        })?;

        let pending =
            pending_operations(&coordinator.common_dir).map_err(JournalError::InvalidJournal)?;
        if let Some(active) = pending.first() {
            return Err(JournalError::ActiveOperation(active.clone()));
        }
        let marker_path = coordinator.common_dir.join("agent-ctl").join(ACTIVE_MARKER);
        if let Some(active) = read_active_marker(&marker_path)? {
            return Err(JournalError::ActiveOperation(active));
        }

        let operation_dir = journal_root.join(operation_id);
        if operation_dir.exists() {
            return Err(JournalError::InvalidJournal(format!(
                "operation id {operation_id:?} already has a journal"
            )));
        }
        let mut files = Vec::with_capacity(changes.len());
        let mut seen = BTreeSet::new();
        for change in changes {
            let relative = normalize_relative_path(&change.path)?;
            if !seen.insert(relative.clone()) {
                return Err(JournalError::DuplicatePath(change.path));
            }
            let target = safe_target(&repo_root, &change.path)?;
            let before = fs::read(&target).map_err(|source| JournalError::Io {
                action: "cannot read migration input".into(),
                path: target.clone(),
                source,
            })?;
            files.push(JournalFile {
                path: relative,
                before,
                after: change.after,
            });
        }
        if files.is_empty() {
            return Err(JournalError::InvalidJournal(
                "migration must replace at least one file".to_string(),
            ));
        }
        let temporary_dir = create_temporary_operation_dir(&journal_root, operation_id)?;

        let document = JournalDocument {
            schema_version: JOURNAL_SCHEMA_VERSION,
            operation_id: operation_id.to_string(),
            worktree: repo_root.to_string_lossy().into_owned(),
            intent: intent.to_string(),
            status: JournalStatus::Prepared,
            files,
        };
        let journal_path = temporary_dir.join("journal.json");
        let journal = Self {
            repo_root,
            coordinator,
            journal_path,
            marker_path,
            document,
        };
        journal
            .persist()
            .map_err(|error| remove_temporary_operation_dir(&temporary_dir, error))?;
        fs::rename(&temporary_dir, &operation_dir).map_err(|source| {
            let cleanup = fs::remove_dir_all(&temporary_dir).err();
            JournalError::Io {
                action: cleanup.map_or_else(
                    || "cannot publish migration journal directory".into(),
                    |cleanup| {
                        format!(
                            "cannot publish migration journal directory (cleanup failed: {cleanup})"
                        )
                    },
                ),
                path: operation_dir.clone(),
                source,
            }
        })?;
        let mut journal = journal;
        journal.journal_path = operation_dir.join("journal.json");
        if let Err(error) = write_new_marker(&journal.marker_path, operation_id) {
            match read_active_marker(&journal.marker_path) {
                Ok(None) => {
                    return Err(remove_unactivated_operation_dir(&operation_dir, error));
                }
                Ok(Some(active)) if active == operation_id => {
                    return Err(JournalError::InvalidJournal(format!(
                        "{error}; prepared journal {operation_id:?} remains active and can be recovered"
                    )));
                }
                Ok(Some(_)) => {
                    return Err(remove_unactivated_operation_dir(&operation_dir, error));
                }
                Err(marker_error) => {
                    return Err(JournalError::InvalidJournal(format!(
                        "{error}; prepared journal {operation_id:?} was retained because marker state could not be checked: {marker_error}"
                    )));
                }
            }
        }
        Ok(journal)
    }

    pub fn load(repo_root: &Path, operation_id: &str) -> Result<Self, JournalError> {
        validate_operation_id(operation_id)?;
        let repo_root = canonical_root(repo_root)?;
        let coordinator = WriteCoordinator::for_repo(&repo_root).map_err(JournalError::Write)?;
        let operation_dir = migration_root(&coordinator).join(operation_id);
        let journal_path = operation_dir.join("journal.json");
        let contents = fs::read(&journal_path).map_err(|source| {
            if source.kind() == io::ErrorKind::NotFound {
                JournalError::MissingOperation(operation_id.to_string())
            } else {
                JournalError::Io {
                    action: "cannot read migration journal".into(),
                    path: journal_path.clone(),
                    source,
                }
            }
        })?;
        let document: JournalDocument = serde_json::from_slice(&contents)
            .map_err(|error| JournalError::InvalidJournal(error.to_string()))?;
        if document.schema_version != JOURNAL_SCHEMA_VERSION
            || document.operation_id != operation_id
            || document.files.is_empty()
        {
            return Err(JournalError::InvalidJournal(
                "unsupported schema, operation id mismatch, or empty file list".to_string(),
            ));
        }
        if document.worktree != repo_root.to_string_lossy() {
            return Err(JournalError::WorktreeMismatch {
                expected: document.worktree.clone(),
                actual: repo_root.to_string_lossy().into_owned(),
            });
        }
        for file in &document.files {
            let path = PathBuf::from(&file.path);
            if normalize_relative_path(&path)? != file.path {
                return Err(JournalError::InvalidJournal(format!(
                    "non-canonical path {:?}",
                    file.path
                )));
            }
        }
        Ok(Self {
            repo_root,
            coordinator,
            journal_path,
            marker_path: coordinator_marker_path(&operation_dir),
            document,
        })
    }

    pub fn operation_id(&self) -> &str {
        &self.document.operation_id
    }

    pub fn intent(&self) -> &str {
        &self.document.intent
    }

    pub fn is_complete(&self) -> bool {
        matches!(
            self.document.status,
            JournalStatus::Complete | JournalStatus::Restored
        )
    }

    pub fn resume(&mut self) -> Result<(), JournalError> {
        self.apply_with_failure_after(None)
    }

    pub fn restore(&mut self) -> Result<(), JournalError> {
        let _guard = self
            .coordinator
            .acquire_lock()
            .map_err(JournalError::Write)?;
        self.activate_for_restore()?;
        if self.document.status == JournalStatus::Restored {
            self.clear_marker()?;
            return Ok(());
        }
        self.preflight_versions()?;
        self.document.status = JournalStatus::Restoring;
        self.persist()?;
        for file in &self.document.files {
            let target = safe_target(&self.repo_root, Path::new(&file.path))?;
            let current = fs::read(&target).map_err(|source| JournalError::Io {
                action: "cannot read migration target during restore".into(),
                path: target.clone(),
                source,
            })?;
            if current == file.before {
                continue;
            }
            if current != file.after {
                return Err(JournalError::Conflict { path: target });
            }
            self.coordinator
                .write_locked(
                    &_guard,
                    &target,
                    ExpectedRevision::from_bytes(&file.after),
                    &file.before,
                )
                .map_err(JournalError::Write)?;
        }
        self.verify_all(false)?;
        self.document.status = JournalStatus::Restored;
        self.persist()?;
        self.clear_marker()
    }

    fn apply_with_failure_after(
        &mut self,
        fail_after_replacement: Option<usize>,
    ) -> Result<(), JournalError> {
        let _guard = self
            .coordinator
            .acquire_lock()
            .map_err(JournalError::Write)?;
        self.require_owned_marker()?;
        if self.document.status == JournalStatus::Complete {
            self.verify_all(true)?;
            self.clear_marker_if_present()?;
            return Ok(());
        }
        if !matches!(
            self.document.status,
            JournalStatus::Prepared | JournalStatus::Applying
        ) {
            return Err(JournalError::InvalidState {
                operation: self.document.operation_id.clone(),
                status: format!("{:?}", self.document.status),
            });
        }
        self.preflight_versions()?;
        self.document.status = JournalStatus::Applying;
        self.persist()?;
        let mut replacements = 0;
        for file in &self.document.files {
            let target = safe_target(&self.repo_root, Path::new(&file.path))?;
            let current = fs::read(&target).map_err(|source| JournalError::Io {
                action: "cannot read migration target during apply".into(),
                path: target.clone(),
                source,
            })?;
            if current == file.after {
                continue;
            }
            if current != file.before {
                return Err(JournalError::Conflict { path: target });
            }
            self.coordinator
                .write_locked(
                    &_guard,
                    &target,
                    ExpectedRevision::from_bytes(&file.before),
                    &file.after,
                )
                .map_err(JournalError::Write)?;
            replacements += 1;
            if fail_after_replacement == Some(replacements) {
                return Err(JournalError::InvalidJournal(format!(
                    "injected interruption after replacement {replacements}"
                )));
            }
        }
        self.verify_all(true)?;
        self.document.status = JournalStatus::Complete;
        self.persist()?;
        self.clear_marker()
    }

    fn activate_for_restore(&self) -> Result<(), JournalError> {
        self.ensure_own_marker()?;
        if self.document.status == JournalStatus::Complete
            && read_active_marker(&self.marker_path)?.is_none()
        {
            if !pending_operations(&self.coordinator.common_dir)
                .map_err(JournalError::InvalidJournal)?
                .is_empty()
            {
                return Err(JournalError::InvalidJournal(
                    "another migration journal is pending".to_string(),
                ));
            }
            write_new_marker(&self.marker_path, &self.document.operation_id)?;
        }
        Ok(())
    }

    fn require_owned_marker(&self) -> Result<(), JournalError> {
        self.ensure_own_marker()
    }

    fn ensure_own_marker(&self) -> Result<(), JournalError> {
        match read_active_marker(&self.marker_path)? {
            Some(active) if active == self.document.operation_id => Ok(()),
            Some(active) if validate_operation_id(&active).is_err() => {
                self.repair_marker_from_journal()
            }
            Some(active) => Err(JournalError::ActiveOperation(active)),
            None if matches!(
                self.document.status,
                JournalStatus::Prepared | JournalStatus::Applying | JournalStatus::Restoring
            ) =>
            {
                self.repair_marker_from_journal()
            }
            None => Ok(()),
        }
    }

    fn repair_marker_from_journal(&self) -> Result<(), JournalError> {
        let pending = pending_operations(&self.coordinator.common_dir)
            .map_err(JournalError::InvalidJournal)?;
        if pending.as_slice() != [self.document.operation_id.as_str()] {
            return Err(JournalError::InvalidJournal(format!(
                "cannot safely repair active migration marker; pending journals: {}",
                pending.join(", ")
            )));
        }
        if read_active_marker(&self.marker_path)?.is_some() {
            fs::remove_file(&self.marker_path).map_err(|source| JournalError::Io {
                action: "cannot replace damaged active migration marker".into(),
                path: self.marker_path.clone(),
                source,
            })?;
        }
        write_new_marker(&self.marker_path, &self.document.operation_id)
    }

    fn verify_all(&self, prepared: bool) -> Result<(), JournalError> {
        for file in &self.document.files {
            let target = safe_target(&self.repo_root, Path::new(&file.path))?;
            let current = fs::read(&target).map_err(|source| JournalError::Io {
                action: "cannot verify migration target".into(),
                path: target.clone(),
                source,
            })?;
            let expected = if prepared { &file.after } else { &file.before };
            if Revision::from_bytes(&current) != Revision::from_bytes(expected)
                || current != *expected
            {
                return Err(JournalError::Conflict { path: target });
            }
        }
        Ok(())
    }

    fn preflight_versions(&self) -> Result<(), JournalError> {
        for file in &self.document.files {
            let target = safe_target(&self.repo_root, Path::new(&file.path))?;
            let current = fs::read(&target).map_err(|source| JournalError::Io {
                action: "cannot inspect migration target before recovery".into(),
                path: target.clone(),
                source,
            })?;
            if current != file.before && current != file.after {
                return Err(JournalError::Conflict { path: target });
            }
        }
        Ok(())
    }

    fn persist(&self) -> Result<(), JournalError> {
        let contents = serde_json::to_vec_pretty(&self.document)
            .map_err(|error| JournalError::Serialization(error.to_string()))?;
        AtomicFile::new(&self.journal_path, AllowOverwrite)
            .write(|file| {
                file.write_all(&contents)?;
                file.sync_all()
            })
            .map_err(|source| match source {
                atomicwrites::Error::Internal(error) | atomicwrites::Error::User(error) => {
                    JournalError::Io {
                        action: "cannot persist migration journal".into(),
                        path: self.journal_path.clone(),
                        source: error,
                    }
                }
            })
    }

    fn clear_marker(&self) -> Result<(), JournalError> {
        match read_active_marker(&self.marker_path)? {
            Some(active) if active == self.document.operation_id => {
                fs::remove_file(&self.marker_path).map_err(|source| JournalError::Io {
                    action: "cannot clear active migration marker".into(),
                    path: self.marker_path.clone(),
                    source,
                })
            }
            Some(active) => Err(JournalError::ActiveOperation(active)),
            None => Ok(()),
        }
    }

    fn clear_marker_if_present(&self) -> Result<(), JournalError> {
        self.clear_marker()
    }
}

fn migration_root(coordinator: &WriteCoordinator) -> PathBuf {
    coordinator.common_dir.join("agent-ctl").join("migrations")
}

pub(crate) fn pending_operations(common_dir: &Path) -> Result<Vec<String>, String> {
    let root = common_dir.join("agent-ctl").join("migrations");
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(format!(
                "cannot inspect migration journals at {}: {error}",
                root.display()
            ))
        }
    };
    let mut pending = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            format!(
                "cannot read migration journal entry in {}: {error}",
                root.display()
            )
        })?;
        let operation_dir = entry.path();
        let metadata = fs::symlink_metadata(&operation_dir).map_err(|error| {
            format!(
                "cannot inspect migration journal entry {}: {error}",
                operation_dir.display()
            )
        })?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(format!(
                "migration journal entry {} is not a regular directory",
                operation_dir.display()
            ));
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') && name.ends_with(".tmp") {
            continue;
        }
        let journal_path = operation_dir.join("journal.json");
        let journal_metadata = match fs::symlink_metadata(&journal_path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(format!(
                    "migration journal {} is not a regular file",
                    journal_path.display()
                ))
            }
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(format!(
                    "migration operation directory {} has no journal",
                    operation_dir.display()
                ))
            }
            Err(error) => {
                return Err(format!(
                    "cannot inspect migration journal {}: {error}",
                    journal_path.display()
                ))
            }
        };
        let _ = journal_metadata;
        let contents = fs::read(&journal_path).map_err(|error| {
            format!(
                "cannot read migration journal {}: {error}",
                journal_path.display()
            )
        })?;
        let document: JournalDocument = serde_json::from_slice(&contents).map_err(|error| {
            format!(
                "invalid migration journal {}: {error}",
                journal_path.display()
            )
        })?;
        if document.schema_version != JOURNAL_SCHEMA_VERSION
            || document.operation_id != name
            || document.files.is_empty()
        {
            return Err(format!(
                "migration journal {} has invalid identity or schema",
                journal_path.display()
            ));
        }
        if !matches!(
            document.status,
            JournalStatus::Complete | JournalStatus::Restored
        ) {
            pending.push(document.operation_id);
        }
    }
    pending.sort();
    if pending.len() > 1 {
        return Err(format!(
            "multiple migration journals are pending: {}",
            pending.join(", ")
        ));
    }
    Ok(pending)
}

fn create_temporary_operation_dir(
    root: &Path,
    operation_id: &str,
) -> Result<PathBuf, JournalError> {
    for _ in 0..100 {
        let nonce = JOURNAL_TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
        let path = root.join(format!(
            ".{operation_id}.{}.{}.tmp",
            std::process::id(),
            nonce
        ));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(JournalError::Io {
                    action: "cannot create temporary migration journal directory".into(),
                    path,
                    source,
                })
            }
        }
    }
    Err(JournalError::InvalidJournal(
        "cannot allocate a unique temporary journal directory".to_string(),
    ))
}

fn remove_temporary_operation_dir(path: &Path, original: JournalError) -> JournalError {
    match fs::remove_dir_all(path) {
        Ok(()) => original,
        Err(cleanup) => JournalError::InvalidJournal(format!(
            "{original}; cannot remove temporary journal directory {}: {cleanup}",
            path.display()
        )),
    }
}

fn remove_unactivated_operation_dir(path: &Path, original: JournalError) -> JournalError {
    match fs::remove_dir_all(path) {
        Ok(()) => original,
        Err(cleanup) => JournalError::InvalidJournal(format!(
            "{original}; cannot remove unactivated journal directory {}: {cleanup}",
            path.display()
        )),
    }
}

fn coordinator_marker_path(operation_dir: &Path) -> PathBuf {
    operation_dir
        .ancestors()
        .nth(2)
        .unwrap_or(operation_dir)
        .join(ACTIVE_MARKER)
}

fn canonical_root(root: &Path) -> Result<PathBuf, JournalError> {
    root.canonicalize().map_err(|source| JournalError::Io {
        action: "cannot resolve repository root".into(),
        path: root.to_path_buf(),
        source,
    })
}

fn validate_operation_id(operation_id: &str) -> Result<(), JournalError> {
    if operation_id.is_empty()
        || operation_id.len() > 80
        || !operation_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(JournalError::InvalidOperationId(operation_id.to_string()));
    }
    Ok(())
}

fn normalize_relative_path(path: &Path) -> Result<String, JournalError> {
    let mut segments = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(segment) => segments.push(segment.to_string_lossy().into_owned()),
            _ => return Err(JournalError::InvalidPath(path.to_path_buf())),
        }
    }
    if segments.is_empty() {
        return Err(JournalError::InvalidPath(path.to_path_buf()));
    }
    Ok(segments.join("/"))
}

fn safe_target(root: &Path, relative_path: &Path) -> Result<PathBuf, JournalError> {
    let normalized = normalize_relative_path(relative_path)?;
    let mut target = root.to_path_buf();
    let segments: Vec<_> = Path::new(&normalized).components().collect();
    for (index, segment) in segments.iter().enumerate() {
        target.push(segment.as_os_str());
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(JournalError::UnsafeTarget(target))
            }
            Ok(metadata) if index + 1 == segments.len() && !metadata.is_file() => {
                return Err(JournalError::UnsafeTarget(target))
            }
            Ok(metadata) if index + 1 < segments.len() && !metadata.is_dir() => {
                return Err(JournalError::UnsafeTarget(target))
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(JournalError::UnsafeTarget(target))
            }
            Err(source) => {
                return Err(JournalError::Io {
                    action: "cannot inspect migration target".into(),
                    path: target,
                    source,
                })
            }
        }
    }
    Ok(target)
}

fn read_active_marker(marker: &Path) -> Result<Option<String>, JournalError> {
    match fs::symlink_metadata(marker) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(JournalError::InvalidJournal(format!(
                "active migration marker {} is not a regular file",
                marker.display()
            )))
        }
        Ok(_) => fs::read_to_string(marker)
            .map(|contents| {
                let Some((operation_id, checksum)) = contents
                    .trim()
                    .strip_prefix("v1:")
                    .and_then(|value| value.split_once(':'))
                else {
                    return Some("\0invalid-marker".to_string());
                };
                let expected_checksum = Revision::from_bytes(operation_id.as_bytes()).to_hex();
                if validate_operation_id(operation_id).is_err() || checksum != expected_checksum {
                    Some("\0invalid-marker".to_string())
                } else {
                    Some(operation_id.to_string())
                }
            })
            .map_err(|source| JournalError::Io {
                action: "cannot read active migration marker".into(),
                path: marker.to_path_buf(),
                source,
            }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(JournalError::Io {
            action: "cannot inspect active migration marker".into(),
            path: marker.to_path_buf(),
            source,
        }),
    }
}

fn write_new_marker(marker: &Path, operation_id: &str) -> Result<(), JournalError> {
    if let Some(active) = read_active_marker(marker)? {
        return Err(JournalError::ActiveOperation(active));
    }
    let parent = marker.parent().ok_or_else(|| {
        JournalError::InvalidJournal("active migration marker has no parent directory".into())
    })?;
    let mut temp = None;
    for _ in 0..100 {
        let nonce = MARKER_TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(
            "active-migration.{}.{}.tmp",
            std::process::id(),
            nonce
        ));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                temp = Some((path, file));
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(JournalError::Io {
                    action: "cannot create temporary active migration marker".into(),
                    path,
                    source,
                })
            }
        }
    }
    let Some((temp_path, mut file)) = temp else {
        return Err(JournalError::InvalidJournal(
            "cannot allocate a unique temporary migration marker".to_string(),
        ));
    };
    let marker_contents = format!(
        "v1:{operation_id}:{}\n",
        Revision::from_bytes(operation_id.as_bytes())
    );
    if let Err(source) = file
        .write_all(marker_contents.as_bytes())
        .and_then(|_| file.sync_all())
    {
        drop(file);
        return Err(cleanup_marker_temp(
            &temp_path,
            JournalError::Io {
                action: "cannot persist temporary active migration marker".into(),
                path: temp_path.clone(),
                source,
            },
        ));
    }
    drop(file);
    if let Err(source) = fs::hard_link(&temp_path, marker) {
        let failure = if source.kind() == io::ErrorKind::AlreadyExists {
            JournalError::ActiveOperation(
                read_active_marker(marker)?.unwrap_or_else(|| "unknown".to_string()),
            )
        } else {
            JournalError::Io {
                action: "cannot publish active migration marker".into(),
                path: marker.to_path_buf(),
                source,
            }
        };
        return Err(cleanup_marker_temp(&temp_path, failure));
    }
    fs::remove_file(&temp_path).map_err(|source| JournalError::Io {
        action: "marker was published, but its temporary file cannot be removed".into(),
        path: temp_path,
        source,
    })
}

fn cleanup_marker_temp(path: &Path, original: JournalError) -> JournalError {
    match fs::remove_file(path) {
        Ok(()) => original,
        Err(cleanup) => JournalError::InvalidJournal(format!(
            "{original}; cannot remove temporary marker {}: {cleanup}",
            path.display()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::process;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!(
                "agent-ctl-migration-journal-{}-{id}",
                process::id()
            ));
            fs::create_dir_all(&path).expect("create test directory");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn prepare_repo(root: &Path, file_count: usize) -> Vec<FileChange> {
        fs::create_dir_all(root.join(".git")).expect("create Git directory");
        let mut changes = Vec::new();
        for index in 0..file_count {
            let relative = PathBuf::from(format!("docs/item-{index}.txt"));
            let target = root.join(&relative);
            fs::create_dir_all(target.parent().expect("target parent")).expect("create parent");
            fs::write(&target, format!("before-{index}")).expect("write baseline");
            changes.push(FileChange {
                path: relative,
                after: format!("after-{index}").into_bytes(),
            });
        }
        changes
    }

    fn read_contents(root: &Path, count: usize) -> Vec<Vec<u8>> {
        (0..count)
            .map(|index| {
                fs::read(root.join(format!("docs/item-{index}.txt"))).expect("read test file")
            })
            .collect()
    }

    #[test]
    fn resumes_after_interruption_at_every_replacement_and_restores_exact_bytes() {
        for fail_after in 1..=3 {
            let temp = TestDirectory::new();
            let repo = temp.path().join("repo");
            let changes = prepare_repo(&repo, 3);
            let mut journal = MigrationJournal::prepare(
                &repo,
                &format!("resume-{fail_after}"),
                "test interrupted migration",
                changes,
            )
            .expect("prepare migration");
            let error = journal
                .apply_with_failure_after(Some(fail_after))
                .expect_err("injected interruption");
            assert!(error.to_string().contains("injected interruption"));

            let marker = repo.join(".git/agent-ctl").join(ACTIVE_MARKER);
            match fail_after {
                1 => fs::write(&marker, b"").expect("truncate active marker"),
                2 => fs::remove_file(&marker).expect("remove active marker"),
                _ => {}
            }
            let coordinator = WriteCoordinator::for_repo(&repo).expect("write coordinator");
            assert!(matches!(
                coordinator.write_if_unchanged(
                    &repo.join("docs/item-0.txt"),
                    ExpectedRevision::from_bytes(b"before-0"),
                    b"unrelated",
                ),
                Err(WriteError::PendingMigration { .. })
            ));

            let mut recovered = MigrationJournal::load(&repo, &format!("resume-{fail_after}"))
                .expect("load migration journal");
            recovered.resume().expect("resume migration");
            assert_eq!(
                read_contents(&repo, 3),
                (0..3)
                    .map(|index| format!("after-{index}").into_bytes())
                    .collect::<Vec<_>>()
            );
            assert!(recovered.is_complete());
            recovered.restore().expect("restore original bytes");
            assert_eq!(
                read_contents(&repo, 3),
                (0..3)
                    .map(|index| format!("before-{index}").into_bytes())
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn preserves_third_version_and_keeps_writers_blocked() {
        let temp = TestDirectory::new();
        let repo = temp.path().join("repo");
        let changes = prepare_repo(&repo, 2);
        let mut journal =
            MigrationJournal::prepare(&repo, "conflict", "preserve manual edits", changes)
                .expect("prepare migration");
        journal
            .apply_with_failure_after(Some(1))
            .expect_err("interrupt first replacement");
        let manually_edited = b"external edit";
        fs::write(repo.join("docs/item-1.txt"), manually_edited).expect("external edit");

        let error = journal.resume().expect_err("third version must conflict");
        assert!(
            error.to_string().contains("docs\\item-1.txt")
                || error.to_string().contains("docs/item-1.txt")
        );
        assert_eq!(
            fs::read(repo.join("docs/item-1.txt")).expect("read external edit"),
            manually_edited
        );
        assert_eq!(
            fs::read(repo.join("docs/item-0.txt")).expect("read prepared replacement"),
            b"after-0"
        );
        assert!(journal
            .restore()
            .expect_err("restore must preflight all targets")
            .to_string()
            .contains("matches neither"));
        assert_eq!(
            fs::read(repo.join("docs/item-0.txt")).expect("read unchanged replacement"),
            b"after-0"
        );
        let coordinator = WriteCoordinator::for_repo(&repo).expect("write coordinator");
        assert!(matches!(
            coordinator.write_if_unchanged(
                &repo.join("docs/item-0.txt"),
                ExpectedRevision::from_bytes(b"after-0"),
                b"unrelated",
            ),
            Err(WriteError::PendingMigration { .. })
        ));
    }

    #[test]
    fn refuses_new_migration_when_a_prepared_journal_lost_its_marker() {
        let temp = TestDirectory::new();
        let repo = temp.path().join("repo");
        let changes = prepare_repo(&repo, 1);
        let journal = MigrationJournal::prepare(
            &repo,
            "pending",
            "recover prepared migration",
            changes.clone(),
        )
        .expect("prepare first migration");
        fs::remove_file(repo.join(".git/agent-ctl").join(ACTIVE_MARKER))
            .expect("remove marker to simulate crash");

        assert!(matches!(
            MigrationJournal::prepare(&repo, "second", "must not overlap", changes),
            Err(JournalError::ActiveOperation(active)) if active == "pending"
        ));

        let mut recovered =
            MigrationJournal::load(&repo, journal.operation_id()).expect("load pending journal");
        recovered.resume().expect("recover prepared journal");
        assert_eq!(
            fs::read(repo.join("docs/item-0.txt")).expect("read migrated file"),
            b"after-0"
        );
    }

    #[test]
    fn rejects_unsafe_or_duplicate_paths_and_wrong_worktree() {
        let temp = TestDirectory::new();
        let repo = temp.path().join("repo");
        let changes = prepare_repo(&repo, 1);
        let mut invalid = changes.clone();
        invalid.push(FileChange {
            path: PathBuf::from("docs/../secret.txt"),
            after: b"bad".to_vec(),
        });
        assert!(matches!(
            MigrationJournal::prepare(&repo, "unsafe", "invalid path", invalid),
            Err(JournalError::InvalidPath(_))
        ));

        let duplicate = vec![changes[0].clone(), changes[0].clone()];
        assert!(matches!(
            MigrationJournal::prepare(&repo, "duplicate", "duplicate target", duplicate),
            Err(JournalError::DuplicatePath(_))
        ));

        let journal = MigrationJournal::prepare(&repo, "worktree", "identity check", changes)
            .expect("prepare migration");
        let other = temp.path().join("other");
        let linked_git_dir = repo.join(".git").join("worktrees").join("other");
        fs::create_dir_all(&linked_git_dir).expect("create linked worktree Git directory");
        fs::create_dir_all(&other).expect("create linked worktree");
        fs::write(
            other.join(".git"),
            format!("gitdir: {}\n", linked_git_dir.display()),
        )
        .expect("write linked worktree Git pointer");
        fs::write(linked_git_dir.join("commondir"), "../..\n")
            .expect("write linked common directory");
        assert!(matches!(
            MigrationJournal::load(&other, "worktree"),
            Err(JournalError::WorktreeMismatch { .. })
        ));
        drop(journal);
    }
}
