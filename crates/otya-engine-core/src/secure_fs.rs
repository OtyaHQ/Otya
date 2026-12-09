#![cfg(target_os = "linux")]

use std::{
    fs::File,
    io::{self, Write},
    os::fd::OwnedFd,
    path::{Component, Path, PathBuf},
};

use rustix::{
    fs::{AtFlags, Mode, OFlags, fchmod, fstat, fsync, mkdirat, open, openat, renameat, unlinkat},
    io::Errno,
    process::geteuid,
};
use serde::Serialize;
use thiserror::Error;

use crate::paths::EnginePaths;

/// Result of creating or validating one private Otya-owned directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PreparedDirectory {
    pub purpose: &'static str,
    pub path: PathBuf,
    pub created: bool,
    pub permissions_hardened: bool,
}

/// Result of opening and hardening one existing private regular file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PreparedFile {
    pub path: PathBuf,
    pub permissions_hardened: bool,
}

/// A filesystem path was unsafe or could not be prepared.
#[derive(Debug, Error)]
pub enum SecureFsError {
    #[error(
        "Otya per-user directories must not be provisioned as root; run as the installing unprivileged OS user"
    )]
    RunningAsRoot,
    #[error("Otya directory path must be absolute: {0}")]
    PathNotAbsolute(PathBuf),
    #[error("Otya directory path contains an unsupported component: {0}")]
    UnsupportedPathComponent(PathBuf),
    #[error("Otya directory path has no final directory component: {0}")]
    MissingFinalComponent(PathBuf),
    #[error(
        "unsafe parent directory {path}: owner uid {owner_uid}, mode {mode:o}; parent directories must be owned by root or the current operator and must not be group/world writable (except root-owned sticky directories)"
    )]
    UnsafeParent {
        path: PathBuf,
        owner_uid: u64,
        mode: u32,
    },
    #[error(
        "Otya directory {path} is owned by uid {actual_uid}, expected current effective uid {expected_uid}"
    )]
    WrongOwner {
        path: PathBuf,
        expected_uid: u64,
        actual_uid: u64,
    },
    #[error("configuration file name must be one plain file-name component: {0}")]
    InvalidFileName(String),
    #[error("configuration file already exists and was not changed: {0}")]
    FileAlreadyExists(PathBuf),
    #[error("managed directory entry already exists and was not changed: {0}")]
    EntryAlreadyExists(PathBuf),
    #[error("managed file is not a regular file: {0}")]
    NotRegularFile(PathBuf),
    #[error(
        "Otya-managed file {path} is owned by uid {actual_uid}, expected current effective uid {expected_uid}"
    )]
    WrongFileOwner {
        path: PathBuf,
        expected_uid: u64,
        actual_uid: u64,
    },
    #[error(
        "writing {path} failed ({write_error}); cleanup of the incomplete file also failed ({cleanup_error})"
    )]
    FileWriteCleanup {
        path: PathBuf,
        write_error: io::Error,
        cleanup_error: io::Error,
    },
    #[error("filesystem operation {operation} failed for {path}: {source}")]
    Io {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Prepare one absolute operator-owned directory with mode 0700.
pub fn prepare_private_directory(path: &Path) -> Result<PreparedDirectory, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    ensure_private_directory("private package directory", path)
}

/// Durably sync the entries of one verified private directory.
pub fn sync_private_directory(path: &Path) -> Result<(), SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    let (directory_fd, _, _) = open_verified_private_directory(path)?;
    fsync(&directory_fd).map_err(|error| io_error("sync private directory entries", path, error))
}

/// Exclusively create one private child directory without following symlinks.
pub fn create_private_subdirectory(
    parent: &Path,
    name: &str,
) -> Result<PathBuf, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    validate_file_name(name)?;
    let (parent_fd, _, _) = open_verified_private_directory(parent)?;
    let path = parent.join(name);
    match mkdirat(&parent_fd, name, Mode::from_raw_mode(0o700)) {
        Ok(()) => {}
        Err(error) if error == Errno::EXIST => {
            return Err(SecureFsError::EntryAlreadyExists(path));
        }
        Err(error) => return Err(io_error("create private subdirectory", &path, error)),
    }
    let child_fd = openat(
        &parent_fd,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(|error| io_error("open created subdirectory", &path, error))?;
    let metadata =
        fstat(&child_fd).map_err(|error| io_error("inspect created subdirectory", &path, error))?;
    if metadata.st_mode & 0o170000 != 0o040000 {
        return Err(SecureFsError::Io {
            operation: "validate created directory type",
            path,
            source: io::Error::from_raw_os_error(20),
        });
    }
    let expected_uid = geteuid().as_raw() as u64;
    let owner_uid = u64::from(metadata.st_uid);
    if owner_uid != expected_uid {
        return Err(SecureFsError::WrongOwner {
            path,
            expected_uid,
            actual_uid: owner_uid,
        });
    }
    fchmod(&child_fd, Mode::from_raw_mode(0o700))
        .map_err(|error| io_error("secure created subdirectory", &path, error))?;
    fsync(&parent_fd).map_err(|error| io_error("sync new subdirectory parent", &path, error))?;
    Ok(path)
}

/// Create a non-executable staging file and return its already-open descriptor.
/// The caller must write, verify and then seal it before publishing its directory.
pub fn create_private_executable_file(
    directory: &Path,
    file_name: &str,
) -> Result<File, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    validate_file_name(file_name)?;
    let (directory_fd, _, _) = open_verified_private_directory(directory)?;
    let path = directory.join(file_name);
    let fd = match openat(
        &directory_fd,
        file_name,
        OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::from_raw_mode(0o600),
    ) {
        Ok(file) => file,
        Err(error) if error == Errno::EXIST => {
            return Err(SecureFsError::FileAlreadyExists(path));
        }
        Err(error) => return Err(io_error("create non-executable staging file", &path, error)),
    };
    let metadata =
        fstat(&fd).map_err(|error| io_error("inspect staging executable", &path, error))?;
    if metadata.st_mode & 0o170000 != 0o100000 {
        return Err(SecureFsError::NotRegularFile(path));
    }
    if u64::from(metadata.st_uid) != geteuid().as_raw() as u64 {
        return Err(SecureFsError::WrongFileOwner {
            path,
            expected_uid: geteuid().as_raw() as u64,
            actual_uid: u64::from(metadata.st_uid),
        });
    }
    fchmod(&fd, Mode::from_raw_mode(0o600))
        .map_err(|error| io_error("secure non-executable staging file", &path, error))?;
    Ok(File::from(fd))
}

/// Seal a verified payload as owner-readable/executable and non-writable.
pub fn seal_private_executable_file(
    file: &File,
    path: &Path,
) -> Result<(), SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    let metadata =
        fstat(file).map_err(|error| io_error("inspect verified executable", path, error))?;
    if metadata.st_mode & 0o170000 != 0o100000 {
        return Err(SecureFsError::NotRegularFile(path.to_path_buf()));
    }
    let expected_uid = geteuid().as_raw() as u64;
    let owner_uid = u64::from(metadata.st_uid);
    if owner_uid != expected_uid {
        return Err(SecureFsError::WrongFileOwner {
            path: path.to_path_buf(),
            expected_uid,
            actual_uid: owner_uid,
        });
    }
    fchmod(file, Mode::from_raw_mode(0o500))
        .map_err(|error| io_error("seal verified executable permissions", path, error))?;
    file.sync_all().map_err(|error| SecureFsError::Io {
        operation: "sync verified executable",
        path: path.to_path_buf(),
        source: error,
    })?;
    Ok(())
}

/// Atomically publish a private staging directory at an absent version name.
/// The parent directory is retained by descriptor for the complete operation.
pub fn publish_private_subdirectory(
    parent: &Path,
    staging_name: &str,
    final_name: &str,
) -> Result<PathBuf, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    validate_file_name(staging_name)?;
    validate_file_name(final_name)?;
    if staging_name == final_name {
        return Err(SecureFsError::InvalidFileName(final_name.to_owned()));
    }
    let (parent_fd, _, _) = open_verified_private_directory(parent)?;
    let staging_path = parent.join(staging_name);
    let staging_fd = openat(
        &parent_fd,
        staging_name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    )
    .map_err(|error| {
        io_error(
            "open staging directory for publication",
            &staging_path,
            error,
        )
    })?;
    let metadata = fstat(&staging_fd).map_err(|error| {
        io_error(
            "inspect staging directory for publication",
            &staging_path,
            error,
        )
    })?;
    if metadata.st_mode & 0o170000 != 0o040000 {
        return Err(SecureFsError::Io {
            operation: "validate staging directory type",
            path: staging_path,
            source: io::Error::from_raw_os_error(20),
        });
    }
    let expected_uid = geteuid().as_raw() as u64;
    let owner_uid = u64::from(metadata.st_uid);
    if owner_uid != expected_uid {
        return Err(SecureFsError::WrongOwner {
            path: staging_path,
            expected_uid,
            actual_uid: owner_uid,
        });
    }
    fchmod(&staging_fd, Mode::from_raw_mode(0o700))
        .map_err(|error| io_error("secure staging directory", &staging_path, error))?;

    let final_path = parent.join(final_name);
    match openat(
        &parent_fd,
        final_name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
    ) {
        Ok(_) => return Err(SecureFsError::EntryAlreadyExists(final_path)),
        Err(error) if error == Errno::NOENT => {}
        Err(error) => {
            return Err(io_error(
                "inspect final version directory",
                &final_path,
                error,
            ));
        }
    }

    renameat(&parent_fd, staging_name, &parent_fd, final_name)
        .map_err(|error| io_error("publish verified module directory", &final_path, error))?;
    fsync(&parent_fd)
        .map_err(|error| io_error("sync published module directory", &final_path, error))?;
    Ok(final_path)
}

/// Create the operator's private directories or verify that existing ones are safe.
///
/// Each path component is opened relative to the already-open parent directory
/// with O_NOFOLLOW. This prevents an intermediate symlink from redirecting an
/// operation outside the selected path. Newly created directories use 0700;
/// an existing final Otya directory owned by this operator is changed to 0700.
///
/// This function is Linux-specific, requires an unprivileged effective UID,
/// and never deletes existing files or directories.
pub fn prepare_engine_directories(
    paths: &EnginePaths,
) -> Result<Vec<PreparedDirectory>, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }

    let mut prepared = Vec::new();
    let targets = [
        ("configuration", paths.config_dir.as_path()),
        ("data", paths.data_dir.as_path()),
        ("state", paths.state_dir.as_path()),
        ("cache", paths.cache_dir.as_path()),
    ];

    for (purpose, path) in targets {
        prepared.push(ensure_private_directory(purpose, path)?);
    }

    if let Some(runtime_dir) = &paths.runtime_dir {
        prepared.push(ensure_private_directory("runtime", runtime_dir)?);
    }

    Ok(prepared)
}

fn ensure_private_directory(
    purpose: &'static str,
    path: &Path,
) -> Result<PreparedDirectory, SecureFsError> {
    let (_directory, created, permissions_hardened) = open_verified_private_directory(path)?;
    Ok(PreparedDirectory {
        purpose,
        path: path.to_path_buf(),
        created,
        permissions_hardened,
    })
}

/// Open a directory by walking from the filesystem root with O_NOFOLLOW.
/// Every intermediate directory must have a trusted owner and safe write mode;
/// the final Otya directory is owned by this operator and hardened to 0700.
fn open_verified_private_directory(path: &Path) -> Result<(OwnedFd, bool, bool), SecureFsError> {
    if !path.is_absolute() {
        return Err(SecureFsError::PathNotAbsolute(path.to_path_buf()));
    }

    let expected_uid = geteuid().as_raw() as u64;
    let mut current = open(
        "/",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| io_error("open filesystem root", path, error))?;

    let mut components = path.components().peekable();
    let mut final_created = false;
    let mut final_hardened = false;
    let mut found_final = false;

    while let Some(component) = components.next() {
        match component {
            Component::RootDir => continue,
            Component::Normal(name) => {
                let is_final = components.peek().is_none();
                let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;

                let (next, created) = match openat(&current, name, flags, Mode::empty()) {
                    Ok(directory) => (directory, false),
                    Err(error) if error == Errno::NOENT => {
                        let created = match mkdirat(&current, name, Mode::from_raw_mode(0o700)) {
                            Ok(()) => true,
                            Err(create_error) if create_error == Errno::EXIST => false,
                            Err(create_error) => {
                                return Err(io_error("create directory", path, create_error));
                            }
                        };
                        let directory =
                            openat(&current, name, flags, Mode::empty()).map_err(|open_error| {
                                io_error(
                                    "open directory without following symlinks",
                                    path,
                                    open_error,
                                )
                            })?;
                        (directory, created)
                    }
                    Err(error) => {
                        return Err(io_error(
                            "open directory without following symlinks",
                            path,
                            error,
                        ));
                    }
                };

                if created {
                    fsync(&current).map_err(|error| {
                        io_error("sync newly created directory parent", path, error)
                    })?;
                }

                let metadata =
                    fstat(&next).map_err(|error| io_error("inspect directory", path, error))?;
                let mode = metadata.st_mode;
                let owner_uid = u64::from(metadata.st_uid);

                if mode & 0o170000 != 0o040000 {
                    return Err(io_error("validate directory type", path, Errno::NOTDIR));
                }

                if is_final {
                    found_final = true;
                    if owner_uid != expected_uid {
                        return Err(SecureFsError::WrongOwner {
                            path: path.to_path_buf(),
                            expected_uid,
                            actual_uid: owner_uid,
                        });
                    }

                    if mode & 0o7777 != 0o700 {
                        fchmod(&next, Mode::from_raw_mode(0o700)).map_err(|error| {
                            io_error("set private directory permissions", path, error)
                        })?;
                        final_hardened = true;
                    }
                    final_created = created;
                } else {
                    let owned_by_trusted_principal = owner_uid == 0 || owner_uid == expected_uid;
                    let group_or_world_writable = mode & 0o022 != 0;
                    let safe_sticky_parent = owner_uid == 0 && mode & 0o1000 != 0;

                    if !owned_by_trusted_principal
                        || (group_or_world_writable && !safe_sticky_parent)
                    {
                        return Err(SecureFsError::UnsafeParent {
                            path: path.to_path_buf(),
                            owner_uid,
                            mode,
                        });
                    }
                }

                current = next;
            }
            Component::CurDir | Component::ParentDir | Component::Prefix(_) => {
                return Err(SecureFsError::UnsupportedPathComponent(path.to_path_buf()));
            }
        }
    }

    if !found_final {
        return Err(SecureFsError::MissingFinalComponent(path.to_path_buf()));
    }

    Ok((current, final_created, final_hardened))
}

/// Prepare only the configuration directory for an explicit config-init action.
pub fn prepare_engine_config_directory(
    paths: &EnginePaths,
) -> Result<PreparedDirectory, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    ensure_private_directory("configuration", &paths.config_dir)
}

fn validate_file_name(file_name: &str) -> Result<(), SecureFsError> {
    if file_name.is_empty()
        || file_name == "."
        || file_name == ".."
        || file_name.contains('/')
        || file_name.contains('\0')
    {
        return Err(SecureFsError::InvalidFileName(file_name.to_owned()));
    }
    Ok(())
}

/// Exclusively create a private file inside a verified operator-owned directory.
///
/// The parent directory is re-opened without following symlinks. O_EXCL means
/// an existing file (including a symlink) is never followed or overwritten.
/// The new file is mode 0600 and its contents are synced before the parent dir.
pub fn create_private_file(
    directory: &Path,
    file_name: &str,
    contents: &[u8],
) -> Result<PathBuf, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }

    validate_file_name(file_name)?;

    let (directory_fd, _, _) = open_verified_private_directory(directory)?;
    let file_path = directory.join(file_name);
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let file_fd =
        match rustix::fs::openat(&directory_fd, file_name, flags, Mode::from_raw_mode(0o600)) {
            Ok(file) => file,
            Err(error) if error == Errno::EXIST => {
                return Err(SecureFsError::FileAlreadyExists(file_path));
            }
            Err(error) => return Err(io_error("create private file", &file_path, error)),
        };

    let mut file = std::fs::File::from(file_fd);
    let write_result = (|| -> io::Result<()> {
        fchmod(&file, Mode::from_raw_mode(0o600)).map_err(io::Error::from)?;
        file.write_all(contents)?;
        file.sync_all()
    })();

    if let Err(write_error) = write_result {
        drop(file);
        return match unlinkat(&directory_fd, file_name, AtFlags::empty()) {
            Ok(()) => Err(SecureFsError::Io {
                operation: "write private file",
                path: file_path,
                source: write_error,
            }),
            Err(cleanup_error) => Err(SecureFsError::FileWriteCleanup {
                path: file_path,
                write_error,
                cleanup_error: cleanup_error.into(),
            }),
        };
    }

    drop(file);
    fsync(&directory_fd)
        .map_err(|error| io_error("sync private file's parent directory", &file_path, error))?;

    Ok(file_path)
}

/// Atomically create or replace an operator-owned private file.
///
/// The target is checked without following symlinks. New contents are written
/// and synced to a unique mode-0600 sibling before an atomic rename publishes
/// them. The parent directory is opened and retained by descriptor throughout.
pub fn replace_private_file(
    directory: &Path,
    file_name: &str,
    contents: &[u8],
) -> Result<PathBuf, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    validate_file_name(file_name)?;

    let (directory_fd, _, _) = open_verified_private_directory(directory)?;
    let file_path = directory.join(file_name);
    let expected_uid = geteuid().as_raw() as u64;

    match openat(
        &directory_fd,
        file_name,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    ) {
        Ok(existing_fd) => {
            let metadata = fstat(&existing_fd)
                .map_err(|error| io_error("inspect replacement target", &file_path, error))?;
            if metadata.st_mode & 0o170000 != 0o100000 {
                return Err(SecureFsError::NotRegularFile(file_path));
            }
            let owner_uid = u64::from(metadata.st_uid);
            if owner_uid != expected_uid {
                return Err(SecureFsError::WrongFileOwner {
                    path: file_path,
                    expected_uid,
                    actual_uid: owner_uid,
                });
            }
            fchmod(&existing_fd, Mode::from_raw_mode(0o600))
                .map_err(|error| io_error("secure replacement target", &file_path, error))?;
        }
        Err(error) if error == Errno::NOENT => {}
        Err(error) => return Err(io_error("inspect replacement target", &file_path, error)),
    }

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary_name = format!(".{file_name}.tmp-{}-{nonce}", std::process::id());
    validate_file_name(&temporary_name)?;
    let temporary_path = directory.join(&temporary_name);
    let temporary_fd = openat(
        &directory_fd,
        temporary_name.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::from_raw_mode(0o600),
    )
    .map_err(|error| io_error("create replacement temporary file", &temporary_path, error))?;

    let mut temporary_file = std::fs::File::from(temporary_fd);
    let write_result = (|| -> io::Result<()> {
        fchmod(&temporary_file, Mode::from_raw_mode(0o600)).map_err(io::Error::from)?;
        temporary_file.write_all(contents)?;
        temporary_file.sync_all()
    })();
    if let Err(write_error) = write_result {
        drop(temporary_file);
        return match unlinkat(&directory_fd, temporary_name.as_str(), AtFlags::empty()) {
            Ok(()) => Err(SecureFsError::Io {
                operation: "write replacement file",
                path: temporary_path,
                source: write_error,
            }),
            Err(cleanup_error) => Err(SecureFsError::FileWriteCleanup {
                path: temporary_path,
                write_error,
                cleanup_error: cleanup_error.into(),
            }),
        };
    }
    drop(temporary_file);

    if let Err(error) = renameat(
        &directory_fd,
        temporary_name.as_str(),
        &directory_fd,
        file_name,
    ) {
        let _ = unlinkat(&directory_fd, temporary_name.as_str(), AtFlags::empty());
        return Err(io_error(
            "atomically publish replacement file",
            &file_path,
            error,
        ));
    }
    fsync(&directory_fd)
        .map_err(|error| io_error("sync replacement parent directory", &file_path, error))?;
    Ok(file_path)
}

/// Open an existing operator-owned regular file without following symlinks.
///
/// The parent directory is verified with the same no-follow descriptor walk as
/// directory creation. The file must be owned by the current operator and is
/// hardened to mode 0600. This function never creates or truncates a file.
pub fn prepare_private_file(
    directory: &Path,
    file_name: &str,
) -> Result<PreparedFile, SecureFsError> {
    if geteuid().is_root() {
        return Err(SecureFsError::RunningAsRoot);
    }
    validate_file_name(file_name)?;

    let (directory_fd, _, _) = open_verified_private_directory(directory)?;
    let file_path = directory.join(file_name);
    let file_fd = openat(
        &directory_fd,
        file_name,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(|error| {
        io_error(
            "open managed file without following symlinks",
            &file_path,
            error,
        )
    })?;

    let metadata =
        fstat(&file_fd).map_err(|error| io_error("inspect managed file", &file_path, error))?;
    if metadata.st_mode & 0o170000 != 0o100000 {
        return Err(SecureFsError::NotRegularFile(file_path));
    }

    let expected_uid = geteuid().as_raw() as u64;
    let owner_uid = u64::from(metadata.st_uid);
    if owner_uid != expected_uid {
        return Err(SecureFsError::WrongFileOwner {
            path: file_path,
            expected_uid,
            actual_uid: owner_uid,
        });
    }

    let permissions_hardened = metadata.st_mode & 0o7777 != 0o600;
    if permissions_hardened {
        fchmod(&file_fd, Mode::from_raw_mode(0o600))
            .map_err(|error| io_error("set managed file permissions", &file_path, error))?;
    }

    Ok(PreparedFile {
        path: file_path,
        permissions_hardened,
    })
}

fn io_error(operation: &'static str, path: &Path, error: Errno) -> SecureFsError {
    SecureFsError::Io {
        operation,
        path: path.to_path_buf(),
        source: error.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    fn temporary_root(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "otya-secure-fs-{}-{nonce}-{label}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("test root should be created");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
            .expect("test root should be private");
        path
    }

    #[test]
    fn creates_private_file_with_owner_only_permissions() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("private-file");
        let config_dir = root.join("config");
        ensure_private_directory("configuration", &config_dir)
            .expect("config directory should be prepared");

        let file = create_private_file(&config_dir, "otya-engine.toml", b"schema_version = 1\n")
            .expect("private config file should be created");
        assert_eq!(
            fs::read(&file).expect("file should be readable"),
            b"schema_version = 1\n"
        );
        assert_eq!(
            fs::metadata(&file)
                .expect("file metadata should be available")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    #[test]
    fn atomically_replaces_private_file_and_preserves_owner_only_mode() {
        if geteuid().is_root() {
            return;
        }
        let root = temporary_root("atomic-replace");
        let config_dir = root.join("config");
        ensure_private_directory("configuration", &config_dir)
            .expect("config directory should be prepared");
        let path = create_private_file(&config_dir, "modules.toml", b"old = true\n")
            .expect("initial file should be created");
        replace_private_file(&config_dir, "modules.toml", b"new = true\n")
            .expect("private file should be replaced");
        assert_eq!(
            fs::read(&path).expect("replacement should be readable"),
            b"new = true\n"
        );
        assert_eq!(
            fs::metadata(&path)
                .expect("metadata should exist")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        fs::remove_dir_all(root).expect("test directory should be removed");
    }

    #[test]
    fn atomic_replace_refuses_symlink_targets() {
        if geteuid().is_root() {
            return;
        }
        let root = temporary_root("atomic-symlink");
        let config_dir = root.join("config");
        ensure_private_directory("configuration", &config_dir)
            .expect("config directory should be prepared");
        let target = root.join("outside");
        fs::write(&target, b"keep").expect("target should be written");
        symlink(&target, config_dir.join("modules.toml")).expect("symlink should be created");
        assert!(replace_private_file(&config_dir, "modules.toml", b"replace").is_err());
        assert_eq!(fs::read(&target).expect("target should remain"), b"keep");
        fs::remove_dir_all(root).expect("test directory should be removed");
    }

    #[test]
    fn refuses_to_overwrite_existing_file_or_follow_existing_symlink() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("no-overwrite");
        let config_dir = root.join("config");
        ensure_private_directory("configuration", &config_dir)
            .expect("config directory should be prepared");
        let existing = config_dir.join("otya-engine.toml");
        fs::write(&existing, b"operator data").expect("existing file should be created");

        assert!(matches!(
            create_private_file(&config_dir, "otya-engine.toml", b"new content"),
            Err(SecureFsError::FileAlreadyExists(_))
        ));
        assert_eq!(
            fs::read(&existing).expect("existing file should remain"),
            b"operator data"
        );

        let target = root.join("outside-target");
        fs::write(&target, b"target data").expect("target should be created");
        let link = config_dir.join("linked.toml");
        symlink(&target, &link).expect("symlink should be created");
        assert!(matches!(
            create_private_file(&config_dir, "linked.toml", b"replacement"),
            Err(SecureFsError::FileAlreadyExists(_))
        ));
        assert_eq!(
            fs::read(&target).expect("target should remain"),
            b"target data"
        );
    }

    #[test]
    fn rejects_file_names_that_are_not_single_components() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("invalid-file-name");
        let config_dir = root.join("config");
        ensure_private_directory("configuration", &config_dir)
            .expect("config directory should be prepared");
        for invalid in [
            "",
            ".",
            "..",
            "../outside.toml",
            "sub/config.toml",
            "/tmp/file",
        ] {
            assert!(matches!(
                create_private_file(&config_dir, invalid, b"content"),
                Err(SecureFsError::InvalidFileName(_))
            ));
        }
    }

    #[test]
    fn prepares_existing_regular_file_and_hardens_its_permissions() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("prepare-file");
        let data_dir = root.join("data");
        ensure_private_directory("data", &data_dir).expect("data directory should be prepared");
        let database = data_dir.join("engine.db");
        fs::write(&database, b"placeholder").expect("placeholder should be written");
        fs::set_permissions(&database, fs::Permissions::from_mode(0o644))
            .expect("broad permissions should be set");

        let prepared =
            prepare_private_file(&data_dir, "engine.db").expect("file should be hardened");
        assert!(prepared.permissions_hardened);
        assert_eq!(
            fs::metadata(&database)
                .expect("file metadata should be available")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        fs::remove_dir_all(root).expect("test tree should be removed");
    }

    #[test]
    fn refuses_to_open_symlinks_and_non_regular_files() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("prepare-file-nofollow");
        let data_dir = root.join("data");
        ensure_private_directory("data", &data_dir).expect("data directory should be prepared");
        let target = root.join("outside.db");
        fs::write(&target, b"target").expect("target should be written");
        symlink(&target, data_dir.join("linked.db")).expect("symlink should be created");

        assert!(prepare_private_file(&data_dir, "linked.db").is_err());
        fs::remove_dir_all(root).expect("test tree should be removed");
    }

    #[test]
    fn creates_private_nested_directories_and_is_idempotent() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("nested");
        let target = root.join("operator").join("otya-engine");
        let first = ensure_private_directory("data", &target).expect("directory should be created");
        assert!(first.created);
        assert_eq!(
            fs::metadata(&target)
                .expect("target should exist")
                .permissions()
                .mode()
                & 0o777,
            0o700
        );

        let second =
            ensure_private_directory("data", &target).expect("existing directory should validate");
        assert!(!second.created);
        assert!(!second.permissions_hardened);

        fs::remove_dir_all(root).expect("test tree should be removed");
    }

    #[test]
    fn hardens_an_existing_operator_owned_directory() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("mode");
        let target = root.join("otya-engine");
        fs::create_dir(&target).expect("target should be created");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755))
            .expect("test permissions should be set");

        let report = ensure_private_directory("config", &target)
            .expect("owned directory should be hardened");
        assert!(report.permissions_hardened);
        assert_eq!(
            fs::metadata(&target)
                .expect("target should exist")
                .permissions()
                .mode()
                & 0o777,
            0o700
        );

        fs::remove_dir_all(root).expect("test tree should be removed");
    }

    #[test]
    fn refuses_symlinked_path_components() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("symlink");
        let real = root.join("real");
        let link = root.join("redirect");
        fs::create_dir(&real).expect("real directory should be created");
        symlink(&real, &link).expect("test symlink should be created");

        let result = ensure_private_directory("data", &link.join("otya-engine"));
        assert!(result.is_err());

        fs::remove_dir_all(root).expect("test tree should be removed");
    }

    #[test]
    fn refuses_group_or_world_writable_non_sticky_parent() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("writable-parent");
        fs::set_permissions(&root, fs::Permissions::from_mode(0o777))
            .expect("test parent permissions should be set");

        let result = ensure_private_directory("data", &root.join("otya-engine"));
        assert!(matches!(result, Err(SecureFsError::UnsafeParent { .. })));

        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))
            .expect("test parent should be restored");
        fs::remove_dir_all(root).expect("test tree should be removed");
    }

    #[test]
    fn rejects_relative_paths() {
        if geteuid().is_root() {
            return;
        }
        let result = ensure_private_directory("data", Path::new("relative/otya-engine"));
        assert!(matches!(result, Err(SecureFsError::PathNotAbsolute(_))));
    }

    #[test]
    fn stages_payload_non_executable_then_seals_and_publishes_private_version() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("module-publication");
        let modules = root.join("modules");
        prepare_private_directory(&modules).expect("module root should be private");
        let module = create_private_subdirectory(&modules, "org.otya.example")
            .expect("module directory should be created");
        let staging = create_private_subdirectory(&module, ".staging-test")
            .expect("staging directory should be created");
        let executable_path = staging.join("module.bin");
        let mut executable = create_private_executable_file(&staging, "module.bin")
            .expect("staging executable file should be created");
        executable
            .write_all(b"verified module bytes")
            .expect("write staged bytes");
        assert_eq!(
            fs::metadata(&executable_path)
                .expect("staging metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "staged content must not be executable before verification"
        );
        seal_private_executable_file(&executable, &executable_path)
            .expect("verified executable should be sealed");
        assert_eq!(
            fs::metadata(&executable_path)
                .expect("sealed metadata")
                .permissions()
                .mode()
                & 0o777,
            0o500
        );
        drop(executable);
        create_private_file(&staging, "manifest.toml", b"signed manifest")
            .expect("signed manifest should be stored privately");

        let final_dir = publish_private_subdirectory(&module, ".staging-test", "release-1-abcd")
            .expect("staging directory should be atomically published");
        assert!(final_dir.join("module.bin").is_file());
        assert!(final_dir.join("manifest.toml").is_file());

        let second_stage = create_private_subdirectory(&module, ".staging-second")
            .expect("second stage should be created");
        assert!(matches!(
            publish_private_subdirectory(&module, ".staging-second", "release-1-abcd"),
            Err(SecureFsError::EntryAlreadyExists(_))
        ));
        fs::remove_dir_all(second_stage).expect("remove second stage");
        fs::remove_dir_all(root).expect("remove test tree");
    }

    #[test]
    fn refuses_symlinked_staging_executable() {
        if geteuid().is_root() {
            return;
        }

        let root = temporary_root("module-symlink");
        let modules = root.join("modules");
        prepare_private_directory(&modules).expect("module root should be private");
        let staging = create_private_subdirectory(&modules, ".staging-link")
            .expect("staging directory should be created");
        let outside = root.join("outside.bin");
        fs::write(&outside, b"outside").expect("outside target should be created");
        symlink(&outside, staging.join("module.bin")).expect("symlink should be created");
        assert!(create_private_executable_file(&staging, "module.bin").is_err());
        assert_eq!(
            fs::read(&outside).expect("outside target must remain"),
            b"outside"
        );
        fs::remove_dir_all(root).expect("remove test tree");
    }
}
