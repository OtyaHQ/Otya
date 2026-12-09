#![forbid(unsafe_code)]

//! Otya Engine's small, embeddable core.
//!
//! The initial core performs local configuration and path resolution only.
//! It does not open sockets, contact providers, read credentials, or create
//! a database as a side effect. Filesystem preparation is an explicit,
//! operator-invoked Linux operation.

mod config;
mod paths;
mod provider;
mod storage;

#[cfg(target_os = "linux")]
mod secure_fs;

pub use config::{
    ConfigDiagnostic, ConfigError, DEFAULT_CONFIG_FILE_NAME, DiagnosticSeverity, EngineConfig,
    EngineRuntimeConfig, ExecutionMode, StorageConfig, ValidationReport, parse_config,
    starter_config_toml,
};
pub use paths::{
    EnginePaths, PathDiagnostic, PathResolutionError, discover_engine_paths,
    discover_engine_paths_for,
};
pub use provider::{
    CredentialReference, CredentialStore, ProjectEnvironment, ProviderAuthMethod,
    ProviderConnection, ProviderKind, ProviderModelError, ProviderProjectGrant,
    ProviderResourceBinding,
};
pub use storage::{
    MAX_STORAGE_KEY_BYTES, MAX_STORAGE_NAMESPACE_BYTES, MAX_STORAGE_SCAN_LIMIT,
    MAX_STORAGE_VALUE_BYTES, Storage, StorageEntry, StorageError, StorageTransaction,
};

#[cfg(target_os = "linux")]
pub use secure_fs::{
    PreparedDirectory, PreparedFile, SecureFsError, create_private_executable_file,
    create_private_file, create_private_subdirectory, prepare_engine_config_directory,
    prepare_engine_directories, prepare_private_directory, prepare_private_file,
    publish_private_subdirectory, replace_private_file, seal_private_executable_file,
    sync_private_directory,
};

/// Version of the configuration schema understood by this core release.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;
