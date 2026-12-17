use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use atomicwrites::{AllowOverwrite, AtomicFile};
use fs2::FileExt;
use sha2::{Digest, Sha256 as Sha256Digest};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Revision([u8; 32]);

impl Revision {
    /// Compute the SHA-256 revision of file contents.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let digest = Sha256Digest::digest(bytes);
        let mut value = [0; 32];
        value.copy_from_slice(&digest);
        Self(value)
    }

    pub fn to_hex(self) -> String {
        let mut output = String::with_capacity(64);
        for byte in self.0 {
            use fmt::Write as _;
            write!(&mut output, "{byte:02x}").expect("writing to a String cannot fail");
        }
        output
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.to_hex())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpectedRevision {
    Missing,
    Sha256(Revision),
}

impl ExpectedRevision {
    /// Require that the target file does not exist.
    pub fn missing() -> Self {
        Self::Missing
    }

    /// Require that the target file has these exact contents.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        Self::Sha256(Revision::from_bytes(bytes))
    }

    fn matches(self, actual: Option<Revision>) -> bool {
        match (self, actual) {
            (Self::Missing, None) => true,
            (Self::Sha256(expected), Some(actual)) => expected == actual,
            _ => false,
        }
    }
}

impl fmt::Display for ExpectedRevision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => formatter.write_str("missing"),
            Self::Sha256(revision) => write!(formatter, "{revision}"),
        }
    }
}

#[derive(Debug)]
pub enum WriteError {
    Repository(String),
    CreateLockDirectory {
        path: PathBuf,
        source: io::Error,
    },
    OpenLock {
        path: PathBuf,
        source: io::Error,
    },
    AcquireLock {
        path: PathBuf,
        source: io::Error,
    },
    ReadTarget {
        path: PathBuf,
        source: io::Error,
    },
    ReadTargetMetadata {
        path: PathBuf,
        source: io::Error,
    },
    SymlinkTarget {
        path: PathBuf,
    },
    StaleRevision {
        expected: ExpectedRevision,
        actual: Option<Revision>,
    },
    Replace {
        path: PathBuf,
        source: atomicwrites::Error<io::Error>,
    },
    ReadBack {
        path: PathBuf,
        source: io::Error,
    },
    ReadBackMismatch {
        expected: Revision,
        actual: Revision,
    },
    PendingMigration {
        operation: String,
    },
}

impl fmt::Display for WriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Repository(message) => {
                write!(formatter, "cannot resolve Git common directory: {message}")
            }
            Self::CreateLockDirectory { path, source } => {
                write!(
                    formatter,
                    "cannot create lock directory {}: {source}",
                    path.display()
                )
            }
            Self::OpenLock { path, source } => {
                write!(
                    formatter,
                    "cannot open workflow lock {}: {source}",
                    path.display()
                )
            }
            Self::AcquireLock { path, source } => {
                write!(
                    formatter,
                    "cannot acquire workflow lock {}: {source}",
                    path.display()
                )
            }
            Self::ReadTarget { path, source } => {
                write!(
                    formatter,
                    "cannot read {} before workflow write: {source}",
                    path.display()
                )
            }
            Self::ReadTargetMetadata { path, source } => {
                write!(
                    formatter,
                    "cannot read permissions for {} before workflow write: {source}",
                    path.display()
                )
            }
            Self::SymlinkTarget { path } => {
                write!(
                    formatter,
                    "refusing to write through symlink: {}",
                    path.display()
                )
            }
            Self::StaleRevision { expected, actual } => {
                let actual =
                    actual.map_or_else(|| "missing".to_string(), |revision| revision.to_hex());
                write!(
                    formatter,
                    "stale workflow revision: expected {expected}, found {actual}"
                )
            }
            Self::Replace { path, source } => {
                write!(
                    formatter,
                    "cannot atomically replace {}: {source}",
                    path.display()
                )
            }
            Self::ReadBack { path, source } => {
                write!(
                    formatter,
                    "cannot read back {} after workflow write: {source}",
                    path.display()
                )
            }
            Self::ReadBackMismatch { expected, actual } => {
                write!(
                    formatter,
                    "workflow write read-back mismatch: expected {expected}, found {actual}"
                )
            }
            Self::PendingMigration { operation } => write!(
                formatter,
                "workflow write blocked by pending migration {operation}; recover it before writing"
            ),
        }
    }
}

impl Error for WriteError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::CreateLockDirectory { source, .. }
            | Self::OpenLock { source, .. }
            | Self::AcquireLock { source, .. }
            | Self::ReadTarget { source, .. }
            | Self::ReadTargetMetadata { source, .. }
            | Self::ReadBack { source, .. } => Some(source),
            Self::Replace { source, .. } => Some(source),
            Self::Repository(_)
            | Self::StaleRevision { .. }
            | Self::SymlinkTarget { .. }
            | Self::ReadBackMismatch { .. }
            | Self::PendingMigration { .. } => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct WriteCoordinator {
    lock_path: PathBuf,
    pub(super) common_dir: PathBuf,
}

pub(super) struct WriteGuard {
    _lock_file: fs::File,
}

impl WriteCoordinator {
    /// Build a coordinator whose OS lock is shared by this clone's worktrees.
    pub fn for_repo(repo_root: &Path) -> Result<Self, WriteError> {
        let common_dir = crate::git::git_common_dir(repo_root).map_err(WriteError::Repository)?;
        let lock_dir = common_dir.join("agent-ctl");
        fs::create_dir_all(&lock_dir).map_err(|source| WriteError::CreateLockDirectory {
            path: lock_dir.clone(),
            source,
        })?;
        Ok(Self {
            lock_path: lock_dir.join("workflow-write.lock"),
            common_dir,
        })
    }

    /// Replace one file only when its current SHA-256 still matches `expected`.
    ///
    /// The coordinator holds the common-directory lock through the revision check,
    /// atomic replacement, and read-back verification.
    pub fn write_if_unchanged(
        &self,
        path: &Path,
        expected: ExpectedRevision,
        content: &[u8],
    ) -> Result<Revision, WriteError> {
        let guard = self.acquire_lock()?;
        self.ensure_no_pending_migration()?;
        self.write_locked(&guard, path, expected, content)
    }

    pub(super) fn acquire_lock(&self) -> Result<WriteGuard, WriteError> {
        let lock_file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&self.lock_path)
            .map_err(|source| WriteError::OpenLock {
                path: self.lock_path.clone(),
                source,
            })?;
        FileExt::lock_exclusive(&lock_file).map_err(|source| WriteError::AcquireLock {
            path: self.lock_path.clone(),
            source,
        })?;
        Ok(WriteGuard {
            _lock_file: lock_file,
        })
    }

    fn ensure_no_pending_migration(&self) -> Result<(), WriteError> {
        match super::migration::journal::pending_operations(&self.common_dir) {
            Ok(pending) if !pending.is_empty() => {
                return Err(WriteError::PendingMigration {
                    operation: pending.join(", "),
                })
            }
            Ok(_) => {}
            Err(error) => {
                return Err(WriteError::PendingMigration {
                    operation: format!("unknown (cannot inspect journal: {error})"),
                })
            }
        }
        let marker = self.common_dir.join("agent-ctl").join("active-migration");
        match fs::symlink_metadata(&marker) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                Err(WriteError::PendingMigration {
                    operation: format!("unknown (invalid marker {})", marker.display()),
                })
            }
            Ok(_) => {
                let operation = fs::read_to_string(&marker).unwrap_or_else(|error| {
                    format!("unknown (cannot read marker {}: {error})", marker.display())
                });
                Err(WriteError::PendingMigration {
                    operation: operation.trim().to_string(),
                })
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(WriteError::PendingMigration {
                operation: format!(
                    "unknown (cannot inspect marker {}: {source})",
                    marker.display()
                ),
            }),
        }
    }

    pub(super) fn write_locked(
        &self,
        _guard: &WriteGuard,
        path: &Path,
        expected: ExpectedRevision,
        content: &[u8],
    ) -> Result<Revision, WriteError> {
        let target_metadata = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(WriteError::SymlinkTarget {
                    path: path.to_path_buf(),
                })
            }
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(WriteError::ReadTargetMetadata {
                    path: path.to_path_buf(),
                    source,
                })
            }
        };
        let actual = match fs::read(path) {
            Ok(bytes) => Some(Revision::from_bytes(&bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(WriteError::ReadTarget {
                    path: path.to_path_buf(),
                    source,
                })
            }
        };
        if !expected.matches(actual) {
            return Err(WriteError::StaleRevision { expected, actual });
        }

        let target_permissions = target_metadata.map(|metadata| metadata.permissions());
        AtomicFile::new(path, AllowOverwrite)
            .write(|file| {
                file.write_all(content)?;
                if let Some(permissions) = &target_permissions {
                    file.set_permissions(permissions.clone())?;
                }
                Ok(())
            })
            .map_err(|source| WriteError::Replace {
                path: path.to_path_buf(),
                source,
            })?;

        let expected_read_back = Revision::from_bytes(content);
        let actual_read_back = fs::read(path)
            .map(|bytes| Revision::from_bytes(&bytes))
            .map_err(|source| WriteError::ReadBack {
                path: path.to_path_buf(),
                source,
            })?;
        if expected_read_back != actual_read_back {
            return Err(WriteError::ReadBackMismatch {
                expected: expected_read_back,
                actual: actual_read_back,
            });
        }
        Ok(actual_read_back)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::process::{self, Command, ExitStatus};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    const CHILD_ROOT: &str = "AGENT_CTL_WRITE_TEST_ROOT";
    const CHILD_TARGET: &str = "AGENT_CTL_WRITE_TEST_TARGET";
    const CHILD_GATE: &str = "AGENT_CTL_WRITE_TEST_GATE";
    const CHILD_READY: &str = "AGENT_CTL_WRITE_TEST_READY";
    const CHILD_MODE: &str = "AGENT_CTL_WRITE_TEST_MODE";
    const CHILD_CONTENT: &str = "AGENT_CTL_WRITE_TEST_CONTENT";

    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            loop {
                let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
                let path = env::temp_dir()
                    .join(format!("agent-ctl-workflow-write-{}-{id}", process::id()));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => {
                        panic!("cannot create test directory {}: {error}", path.display())
                    }
                }
            }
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

    fn make_repo(root: &Path) {
        fs::create_dir_all(root.join(".git")).expect("create test Git directory");
    }

    fn make_linked_repo(common_dir: &Path, root: &Path, name: &str) {
        let git_dir = common_dir.join("worktrees").join(name);
        fs::create_dir_all(&git_dir).expect("create worktree Git directory");
        fs::create_dir_all(root).expect("create linked worktree");
        fs::write(
            root.join(".git"),
            format!("gitdir: {}\n", git_dir.display()),
        )
        .expect("write worktree Git pointer");
        fs::write(git_dir.join("commondir"), "../..\n").expect("write common-dir pointer");
    }

    fn spawn_helper(root: &Path, mode: &str) -> Command {
        let mut command = Command::new(env::current_exe().expect("resolve test executable"));
        command
            .arg("--exact")
            .arg("workflow::write::tests::process_helper")
            .arg("--nocapture")
            .env(CHILD_ROOT, root)
            .env(CHILD_MODE, mode);
        command
    }

    fn wait_for_file(path: &Path, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while !path.exists() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {}",
                path.display()
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn writes_only_when_expected_revision_matches() {
        let temp = TestDirectory::new();
        let root = temp.path().join("repo");
        make_repo(&root);
        let target = root.join("card.md");
        let unrelated = root.join("other.md");
        fs::write(&target, b"before").expect("create target");
        fs::write(&unrelated, b"unrelated").expect("create unrelated file");
        let coordinator = WriteCoordinator::for_repo(&root).expect("create coordinator");

        let result = coordinator.write_if_unchanged(
            &target,
            ExpectedRevision::from_bytes(b"stale"),
            b"after",
        );
        assert!(matches!(result, Err(WriteError::StaleRevision { .. })));
        assert_eq!(fs::read(&target).expect("read unchanged target"), b"before");
        assert_eq!(
            fs::read(&unrelated).expect("read unrelated file"),
            b"unrelated"
        );

        let revision = coordinator
            .write_if_unchanged(&target, ExpectedRevision::from_bytes(b"before"), b"after")
            .expect("write at matching revision");
        assert_eq!(revision, Revision::from_bytes(b"after"));
        assert_eq!(fs::read(&target).expect("read updated target"), b"after");
    }

    #[test]
    fn creates_only_when_expected_to_be_missing() {
        let temp = TestDirectory::new();
        let root = temp.path().join("repo");
        make_repo(&root);
        let target = root.join("new-card.md");
        let coordinator = WriteCoordinator::for_repo(&root).expect("create coordinator");

        coordinator
            .write_if_unchanged(&target, ExpectedRevision::missing(), b"created")
            .expect("create at missing revision");
        assert_eq!(fs::read(&target).expect("read created file"), b"created");

        let result = coordinator.write_if_unchanged(
            &target,
            ExpectedRevision::missing(),
            b"must-not-replace",
        );
        assert!(matches!(result, Err(WriteError::StaleRevision { .. })));
        assert_eq!(fs::read(&target).expect("read preserved file"), b"created");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_to_replace_a_symlink() {
        use std::os::unix::fs::symlink;

        let temp = TestDirectory::new();
        let root = temp.path().join("repo");
        make_repo(&root);
        let target = root.join("card.md");
        let link = root.join("linked-card.md");
        fs::write(&target, b"before").expect("create target");
        symlink(&target, &link).expect("create symlink");
        let coordinator = WriteCoordinator::for_repo(&root).expect("create coordinator");

        let result = coordinator.write_if_unchanged(
            &link,
            ExpectedRevision::from_bytes(b"before"),
            b"after",
        );

        assert!(matches!(result, Err(WriteError::SymlinkTarget { .. })));
        assert!(fs::symlink_metadata(&link)
            .expect("read link metadata")
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&target).expect("read original target"), b"before");
    }

    #[cfg(unix)]
    #[test]
    fn preserves_target_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let temp = TestDirectory::new();
        let root = temp.path().join("repo");
        make_repo(&root);
        let target = root.join("card.md");
        fs::write(&target, b"before").expect("create target");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o640))
            .expect("set target permissions");
        let coordinator = WriteCoordinator::for_repo(&root).expect("create coordinator");

        coordinator
            .write_if_unchanged(&target, ExpectedRevision::from_bytes(b"before"), b"after")
            .expect("write at matching revision");

        let mode = fs::metadata(&target)
            .expect("read updated target metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o640);
    }

    #[test]
    fn linked_worktrees_resolve_the_same_lock() {
        let temp = TestDirectory::new();
        let common_dir = temp.path().join("common.git");
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        make_linked_repo(&common_dir, &first, "first");
        make_linked_repo(&common_dir, &second, "second");

        let first_coordinator = WriteCoordinator::for_repo(&first).expect("first coordinator");
        let second_coordinator = WriteCoordinator::for_repo(&second).expect("second coordinator");
        assert_eq!(first_coordinator.lock_path, second_coordinator.lock_path);
        assert_eq!(
            first_coordinator.lock_path,
            crate::git::clean_path(&common_dir)
                .join("agent-ctl")
                .join("workflow-write.lock")
        );
    }

    #[test]
    fn competing_processes_allow_one_write_and_report_one_conflict() {
        let temp = TestDirectory::new();
        let common_dir = temp.path().join("common.git");
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        make_linked_repo(&common_dir, &first, "first");
        make_linked_repo(&common_dir, &second, "second");
        let target = temp.path().join("card.md");
        fs::write(&target, b"initial").expect("create initial target");
        let gate = temp.path().join("start");
        let first_ready = temp.path().join("first-ready");
        let second_ready = temp.path().join("second-ready");

        let mut first_process = spawn_helper(&first, "write")
            .env(CHILD_TARGET, &target)
            .env(CHILD_GATE, &gate)
            .env(CHILD_READY, &first_ready)
            .env(CHILD_CONTENT, "first")
            .spawn()
            .expect("start first writer");
        let mut second_process = spawn_helper(&second, "write")
            .env(CHILD_TARGET, &target)
            .env(CHILD_GATE, &gate)
            .env(CHILD_READY, &second_ready)
            .env(CHILD_CONTENT, "second")
            .spawn()
            .expect("start second writer");

        wait_for_file(&first_ready, Duration::from_secs(10));
        wait_for_file(&second_ready, Duration::from_secs(10));
        fs::write(&gate, b"go").expect("release writer processes");
        let first_status = first_process.wait().expect("wait for first writer");
        let second_status = second_process.wait().expect("wait for second writer");
        let outcomes = [child_code(first_status), child_code(second_status)];
        assert!(
            outcomes.contains(&0),
            "one writer must succeed: {outcomes:?}"
        );
        assert!(
            outcomes.contains(&10),
            "one writer must conflict: {outcomes:?}"
        );
        assert_ne!(outcomes[0], outcomes[1], "exactly one writer must succeed");
        let final_contents = fs::read(&target).expect("read winning content");
        assert!(final_contents == b"first" || final_contents == b"second");
    }

    #[test]
    fn process_exit_releases_the_lock() {
        let temp = TestDirectory::new();
        let root = temp.path().join("repo");
        make_repo(&root);
        let ready = temp.path().join("lock-held");
        let status = spawn_helper(&root, "lock-and-exit")
            .env(CHILD_READY, &ready)
            .spawn()
            .expect("start lock holder")
            .wait()
            .expect("wait for lock holder");
        assert!(status.success(), "lock holder failed: {status}");
        assert!(ready.exists(), "child did not acquire the lock before exit");

        let coordinator = WriteCoordinator::for_repo(&root).expect("create coordinator");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&coordinator.lock_path)
            .expect("open released lock file");
        FileExt::try_lock_exclusive(&file).expect("process exit must release the OS lock");
    }

    #[test]
    fn process_helper() {
        let Some(root) = env::var_os(CHILD_ROOT).map(PathBuf::from) else {
            return;
        };
        let mode = env::var(CHILD_MODE).expect("read helper mode");
        let coordinator = WriteCoordinator::for_repo(&root).expect("create child coordinator");

        match mode.as_str() {
            "write" => {
                let target = PathBuf::from(env::var_os(CHILD_TARGET).expect("read target path"));
                let gate = PathBuf::from(env::var_os(CHILD_GATE).expect("read gate path"));
                let ready = PathBuf::from(env::var_os(CHILD_READY).expect("read ready path"));
                let content = env::var(CHILD_CONTENT).expect("read content").into_bytes();
                fs::write(&ready, b"ready").expect("signal writer readiness");
                wait_for_file(&gate, Duration::from_secs(10));
                match coordinator.write_if_unchanged(
                    &target,
                    ExpectedRevision::from_bytes(b"initial"),
                    &content,
                ) {
                    Ok(_) => process::exit(0),
                    Err(WriteError::StaleRevision { .. }) => process::exit(10),
                    Err(error) => {
                        eprintln!("writer failed unexpectedly: {error}");
                        process::exit(20);
                    }
                }
            }
            "lock-and-exit" => {
                let lock_file = OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .read(true)
                    .write(true)
                    .open(&coordinator.lock_path)
                    .expect("open child lock file");
                FileExt::lock_exclusive(&lock_file).expect("acquire child lock");
                let ready = PathBuf::from(env::var_os(CHILD_READY).expect("read lock-ready path"));
                fs::write(ready, b"locked").expect("signal lock ownership");
                process::exit(0);
            }
            other => panic!("unknown child mode {other}"),
        }
    }

    fn child_code(status: ExitStatus) -> i32 {
        status.code().unwrap_or(-1)
    }
}
