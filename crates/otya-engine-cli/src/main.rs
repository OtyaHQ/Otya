#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, Subcommand};
use otya_engine_core::{
    DiagnosticSeverity, StorageConfig, discover_engine_paths_for, parse_config,
};

#[cfg(target_os = "linux")]
use otya_engine_core::{DEFAULT_CONFIG_FILE_NAME, starter_config_toml};

#[cfg(target_os = "linux")]
use otya_engine_core::Storage;

#[cfg(target_os = "linux")]
use otya_engine_operations::{EnqueueRequest, OperationQueue};

#[cfg(target_os = "linux")]
use otya_engine_storage_sqlite::{SqliteOptions, SqliteStore};

#[cfg(target_os = "linux")]
use otya_engine_supervisor::{
    CheckpointStatus, ExecutionGrant, HandlerControl, HandlerFailure, OperationContext,
    OperationHandler, OperationSupervisor, SupervisorClock, TickOutcome, WorkerLease, WorkerRunner,
    WorkerRunnerConfig,
};

#[cfg(target_os = "linux")]
use otya_engine_modules::{
    ModuleError, ModuleHandlerRegistrar, ModuleManifest, ModuleOperation, ModuleRegistry,
    OperationModule, OperatorModuleApproval, MODULE_API_VERSION,
};

#[cfg(target_os = "linux")]
use std::{
    fs::File,
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[cfg(target_os = "linux")]
use rustix::{
    fs::{Mode, OFlags, fchmod, fstat, open},
    process::geteuid,
};

#[derive(Debug, Parser)]
#[command(
    name = "otya",
    version,
    about = "Operate a locally installed Otya Engine",
    long_about = "Otya Engine runs in the environment selected and operated by its installer. These commands perform local checks only unless an explicit create or install action is selected."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print engine version and build information.
    Version,
    /// Inspect local host information without contacting external services.
    Doctor {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Show or explicitly prepare this operator's local engine directories.
    Paths {
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
        /// Explicitly create private directories and enforce owner-only permissions.
        #[arg(long)]
        create: bool,
        /// Use a separate local installation namespace (1-48 lowercase letters, digits, underscores or hyphens).
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
    /// Validate operator-owned engine configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Initialize or check an operator-owned local storage backend.
    Storage {
        #[command(subcommand)]
        command: StorageCommand,
    },
    /// Run an explicit local worker diagnostic through the durable operation journal.
    #[cfg(target_os = "linux")]
    Worker {
        #[command(subcommand)]
        command: WorkerCommand,
    },
}

#[derive(Debug, Subcommand)]
enum StorageCommand {
    /// Explicitly initialize the configured SQLite database and schema.
    Init {
        #[arg(long, value_name = "FILE")]
        config: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Check an existing database without creating a missing file or running migrations.
    Check {
        #[arg(long, value_name = "FILE")]
        config: PathBuf,
        #[arg(long)]
        json: bool,
    },
}

#[cfg(target_os = "linux")]
#[derive(Debug, Subcommand)]
enum WorkerCommand {
    /// Enqueue and execute one SQLite health check using the local supervisor.
    SelfCheck {
        /// Use a specific validated engine configuration file (defaults to this installation's config).
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,
        /// Use a separate local installation namespace.
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Add a durable local storage-health operation for a running worker to process.
    EnqueueHealthCheck {
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run the local worker in the foreground; service managers should supervise this process.
    Run {
        #[arg(long, value_name = "FILE")]
        config: Option<PathBuf>,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        /// Delay between polls when the queue is idle (100-60000 ms).
        #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(100..=60000))]
        poll_interval_ms: u64,
        /// Maximum simultaneous local handler invocations (1-64).
        #[arg(long, default_value_t = 1)]
        max_concurrency: usize,
        /// Run exactly one bounded batch and exit. Intended for diagnostics and automation.
        #[arg(long)]
        once: bool,
        #[arg(long)]
        json: bool,
    },
    /// Show the local worker process status.
    Status {
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Request graceful shutdown of the local worker.
    Stop {
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// Create a private starter configuration without overwriting existing files.
    Init {
        /// Use a separate local installation namespace (1-48 lowercase letters, digits, underscores or hyphens).
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Parse and validate a TOML configuration file.
    Validate {
        #[arg(long, value_name = "FILE")]
        file: PathBuf,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.command {
        Command::Version => {
            println!("Otya Engine {}", env!("CARGO_PKG_VERSION"));
            println!("mode: local / operator-controlled");
        }
        Command::Doctor { json } => {
            let report = doctor_report();
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|error| format!("could not encode diagnostics: {error}"))?
                );
            } else {
                println!("Otya Engine local diagnostics");
                println!("version: {}", env!("CARGO_PKG_VERSION"));
                println!(
                    "host: {} / {}",
                    std::env::consts::OS,
                    std::env::consts::ARCH
                );
                println!("network: not used by this diagnostic");
                println!("result: {}", report.result);
                for check in report.checks {
                    println!("- {} [{}]: {}", check.name, check.status, check.detail);
                }
            }
        }
        Command::Paths {
            json,
            create,
            instance,
        } => show_paths(json, create, instance.as_deref())?,
        Command::Config { command } => match command {
            ConfigCommand::Init { instance, json } => init_config(instance.as_deref(), json)?,
            ConfigCommand::Validate { file, json } => validate_config(&file, json)?,
        },
        Command::Storage { command } => match command {
            StorageCommand::Init { config, json } => storage_action(&config, true, json)?,
            StorageCommand::Check { config, json } => storage_action(&config, false, json)?,
        },
        #[cfg(target_os = "linux")]
        Command::Worker { command } => match command {
            WorkerCommand::SelfCheck {
                config,
                instance,
                json,
            } => worker_self_check(config.as_deref(), instance.as_deref(), json)?,
            WorkerCommand::EnqueueHealthCheck {
                config,
                instance,
                json,
            } => enqueue_health_check(config.as_deref(), instance.as_deref(), json)?,
            WorkerCommand::Run {
                config,
                instance,
                poll_interval_ms,
                max_concurrency,
                once,
                json,
            } => worker_run(
                config.as_deref(),
                instance.as_deref(),
                poll_interval_ms,
                max_concurrency,
                once,
                json,
            )?,
            WorkerCommand::Status { instance, json } => worker_status(instance.as_deref(), json)?,
            WorkerCommand::Stop { instance, json } => worker_stop(instance.as_deref(), json)?,
        },
    }
    Ok(())
}

#[derive(serde::Serialize)]
struct DoctorReport {
    /// Diagnostic execution status, not a certification that the host is production-ready.
    result: &'static str,
    checks: Vec<DoctorCheck>,
}

#[derive(serde::Serialize)]
struct DoctorCheck {
    name: &'static str,
    status: &'static str,
    detail: String,
}

#[derive(serde::Serialize)]
struct PreparedDirectoryView {
    purpose: String,
    path: String,
    created: bool,
    permissions_hardened: bool,
}

fn doctor_report() -> DoctorReport {
    DoctorReport {
        result: "diagnostic_completed",
        checks: vec![
            DoctorCheck {
                name: "execution_mode",
                status: "informational",
                detail: "Local-only diagnostics; no provider or Otya service contacted.".to_owned(),
            },
            DoctorCheck {
                name: "host",
                status: "detected",
                detail: format!("{} / {}", std::env::consts::OS, std::env::consts::ARCH),
            },
            DoctorCheck {
                name: "linux_worker",
                status: "experimental",
                detail: "Foreground Linux worker polling, graceful stop/status and one-shot diagnostics are available; application handler hosting and automatic service installation remain outside this CLI.".to_owned(),
            },
        ],
    }
}

fn show_paths(json: bool, create: bool, instance: Option<&str>) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let prepared = if create {
        #[cfg(target_os = "linux")]
        {
            otya_engine_core::prepare_engine_directories(&paths)
                .map_err(|error| {
                    format!(
                        "{error}. Earlier directories may already have been prepared; existing files were not deleted."
                    )
                })?
                .into_iter()
                .map(|directory| PreparedDirectoryView {
                    purpose: directory.purpose.to_owned(),
                    path: directory.path.display().to_string(),
                    created: directory.created,
                    permissions_hardened: directory.permissions_hardened,
                })
                .collect::<Vec<_>>()
        }
        #[cfg(not(target_os = "linux"))]
        {
            return Err("directory preparation is currently implemented only for Linux".to_owned());
        }
    } else {
        Vec::new()
    };

    if json {
        let output = serde_json::json!({
            "paths": &paths,
            "create_requested": create,
            "prepared_directories": &prepared,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&output)
                .map_err(|error| format!("could not encode path report: {error}"))?
        );
        return Ok(());
    }

    println!("Otya Engine paths for the current operator");
    println!(
        "instance: {}",
        paths.instance.as_deref().unwrap_or("default")
    );
    println!("config:  {}", paths.config_dir.display());
    println!("data:    {}", paths.data_dir.display());
    println!("state:   {}", paths.state_dir.display());
    println!("cache:   {}", paths.cache_dir.display());
    match &paths.runtime_dir {
        Some(path) => println!("runtime: {}", path.display()),
        None => println!("runtime: unavailable (required before enabling per-user service mode)"),
    }

    for diagnostic in &paths.diagnostics {
        println!("warning [{}]: {}", diagnostic.code, diagnostic.message);
    }

    if create {
        println!();
        println!("Private directories prepared:");
        for directory in &prepared {
            println!(
                "- {}: {} (created: {}, permissions_hardened: {})",
                directory.purpose,
                directory.path,
                directory.created,
                directory.permissions_hardened
            );
        }
        println!("Existing files and data were not deleted.");
    } else {
        println!();
        println!("Read-only path inspection: no directories or files were changed.");
        println!("Use --create to explicitly prepare owner-only Otya directories.");
    }

    Ok(())
}

fn init_config(instance: Option<&str>, json: bool) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;

    #[cfg(target_os = "linux")]
    {
        let directory = otya_engine_core::prepare_engine_config_directory(&paths)
            .map_err(|error| error.to_string())?;
        let starter = parse_config(starter_config_toml())
            .map_err(|error| format!("internal starter configuration is invalid: {error}"))?;
        let validation = starter.validate();
        if !validation.is_valid() {
            return Err("internal starter configuration failed validation".to_owned());
        }

        let config_path = otya_engine_core::create_private_file(
            &paths.config_dir,
            DEFAULT_CONFIG_FILE_NAME,
            starter_config_toml().as_bytes(),
        )
        .map_err(|error| match error {
            otya_engine_core::SecureFsError::FileAlreadyExists(path) => format!(
                "{} already exists; it was not changed. Validate or back it up before making any manual changes.",
                path.display()
            ),
            other => other.to_string(),
        })?;

        if json {
            let output = serde_json::json!({
                "created": true,
                "path": config_path,
                "mode": "0600",
                "config_directory": {
                    "path": directory.path,
                    "created": directory.created,
                    "permissions_hardened": directory.permissions_hardened
                },
                "instance": paths.instance,
                "validation": validation
            });
            println!(
                "{}",
                serde_json::to_string_pretty(&output)
                    .map_err(|error| format!("could not encode initialization result: {error}"))?
            );
        } else {
            println!("Created private Otya Engine configuration:");
            println!("file: {}", config_path.display());
            println!("mode: 0600 (owner read/write only)");
            println!(
                "instance: {}",
                paths.instance.as_deref().unwrap_or("default")
            );
            for diagnostic in &validation.diagnostics {
                let level = match diagnostic.severity {
                    DiagnosticSeverity::Warning => "warning",
                    DiagnosticSeverity::Error => "error",
                };
                println!("[{level}] {}: {}", diagnostic.code, diagnostic.message);
            }
            println!("No existing configuration or data was overwritten.");
        }
        Ok(())
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = paths;
        Err(
            "secure configuration initialization is currently implemented only for Linux"
                .to_owned(),
        )
    }
}

fn storage_action(file: &Path, initialize: bool, json: bool) -> Result<(), String> {
    let source = fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let config = parse_config(&source).map_err(|error| format!("{}: {error}", file.display()))?;
    if !config.validate().is_valid() {
        return Err(format!(
            "{}: configuration validation failed",
            file.display()
        ));
    }

    match &config.storage {
        StorageConfig::Memory => {
            if initialize {
                return Err(
                    "configuration selects memory storage; it is volatile and has no database file to initialize. Select SQLite for persistent local storage.".to_owned()
                );
            }
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "backend": "memory",
                        "persistent": false,
                        "status": "ephemeral"
                    })
                );
            } else {
                println!("Storage backend: memory");
                println!("status: ephemeral (no persistent database file exists)");
            }
            Ok(())
        }
        StorageConfig::Sqlite {
            path,
            busy_timeout_ms,
        } => {
            #[cfg(target_os = "linux")]
            {
                let options = SqliteOptions {
                    busy_timeout: Duration::from_millis(*busy_timeout_ms),
                };
                let store = if initialize {
                    SqliteStore::open_with_options(path, options)
                } else {
                    SqliteStore::open_existing_with_options(path, options)
                }
                .map_err(|error| error.to_string())?;
                Storage::health_check(&store).map_err(|error| error.to_string())?;
                let schema_version = store.schema_version().map_err(|error| error.to_string())?;
                let integrity = store.integrity_check().map_err(|error| error.to_string())?;
                if !integrity.is_ok() {
                    return Err(format!(
                        "SQLite integrity check failed: {}",
                        integrity.messages.join("; ")
                    ));
                }
                let status = if initialize { "initialized" } else { "healthy" };

                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "backend": "sqlite",
                            "path": store.path().display().to_string(),
                            "status": status,
                            "schema_version": schema_version,
                            "integrity": integrity.messages
                        }))
                        .map_err(|error| format!("could not encode storage report: {error}"))?
                    );
                } else {
                    println!("SQLite storage {status}");
                    println!("database: {}", store.path().display());
                    println!("schema version: {schema_version}");
                    println!("integrity: {}", integrity.messages.join(", "));
                    println!("No network connection was made.");
                }
                Ok(())
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = (path, busy_timeout_ms, initialize, json);
                Err("the secure SQLite adapter is currently supported on Linux only".to_owned())
            }
        }
    }
}

#[cfg(target_os = "linux")]
const HEALTH_MODULE_ID: &str = "org.otya.engine.health";
#[cfg(target_os = "linux")]
const LOCAL_SELF_CHECK_SCOPE: &str = "module.org.otya.engine.health";
#[cfg(target_os = "linux")]
const LOCAL_SELF_CHECK_KIND: &str = "org.otya.engine.health.check";

#[cfg(target_os = "linux")]
static HEALTH_MODULE_OPERATIONS: [ModuleOperation; 1] = [
    ModuleOperation::new(LOCAL_SELF_CHECK_KIND, &[]),
];

#[cfg(target_os = "linux")]
static HEALTH_MODULE_MANIFEST: ModuleManifest = ModuleManifest {
    id: HEALTH_MODULE_ID,
    name: "Otya Local Health",
    version: env!("CARGO_PKG_VERSION"),
    module_api_version: MODULE_API_VERSION,
    operations: &HEALTH_MODULE_OPERATIONS,
};

#[cfg(target_os = "linux")]
struct SystemClock;

#[cfg(target_os = "linux")]
impl SupervisorClock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64
    }
}

#[cfg(target_os = "linux")]
struct StorageHealthHandler {
    store: Arc<SqliteStore>,
}

#[cfg(target_os = "linux")]
impl OperationHandler for StorageHealthHandler {
    fn execute(
        &self,
        _operation: &OperationContext,
        control: &mut HandlerControl<'_, '_>,
    ) -> Result<serde_json::Value, HandlerFailure> {
        match control.checkpoint()? {
            CheckpointStatus::Continue => {}
            CheckpointStatus::ShutdownRequested => {
                return Err(HandlerFailure::retry_after(
                    "local worker shutdown requested before health check",
                    1_000,
                ));
            }
        }

        self.store.health_check().map_err(|error| {
            HandlerFailure::permanent(format!("SQLite health check failed: {error}"))
        })?;

        Ok(serde_json::json!({
            "status": "healthy",
            "check": "sqlite_storage"
        }))
    }
}


#[cfg(target_os = "linux")]
struct StorageHealthModule {
    store: Arc<SqliteStore>,
}

#[cfg(target_os = "linux")]
impl OperationModule for StorageHealthModule {
    fn manifest(&self) -> &'static ModuleManifest {
        &HEALTH_MODULE_MANIFEST
    }

    fn register_handlers(
        &self,
        registrar: &mut ModuleHandlerRegistrar<'_>,
    ) -> Result<(), ModuleError> {
        registrar.register(
            LOCAL_SELF_CHECK_KIND,
            StorageHealthHandler {
                store: Arc::clone(&self.store),
            },
        )
    }
}

#[cfg(target_os = "linux")]
fn register_local_health_module(
    supervisor: &mut OperationSupervisor<'_>,
    store: Arc<SqliteStore>,
) -> Result<ExecutionGrant, String> {
    // This approval is compiled into the trusted host. Module metadata cannot
    // construct or expand the operator's approval decision.
    let approval = OperatorModuleApproval::new(
        HEALTH_MODULE_ID,
        true,
        std::iter::empty::<String>(),
    )
    .map_err(|error| error.to_string())?;
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(StorageHealthModule { store }, approval)
        .map_err(|error| error.to_string())?;
    let grant = registry
        .execution_grant_for(HEALTH_MODULE_ID)
        .map_err(|error| error.to_string())?;
    registry
        .attach_handlers(supervisor)
        .map_err(|error| error.to_string())?;
    Ok(grant)
}

#[cfg(target_os = "linux")]
fn random_hex(byte_count: usize) -> Result<String, String> {
    let mut bytes = vec![0_u8; byte_count];
    File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .map_err(|error| format!("cannot obtain operating-system randomness: {error}"))?;

    let mut output = String::with_capacity(byte_count.saturating_mul(2));
    for byte in bytes {
        output.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        output.push(char::from(b"0123456789abcdef"[(byte & 0x0f) as usize]));
    }
    Ok(output)
}

#[cfg(target_os = "linux")]
fn worker_self_check(
    config_file: Option<&Path>,
    instance: Option<&str>,
    json: bool,
) -> Result<(), String> {
    let config_path = match config_file {
        Some(file) => file.to_path_buf(),
        None => discover_engine_paths_for(instance)
            .map_err(|error| error.to_string())?
            .config_dir
            .join(DEFAULT_CONFIG_FILE_NAME),
    };
    let source = fs::read_to_string(&config_path)
        .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
    let config =
        parse_config(&source).map_err(|error| format!("{}: {error}", config_path.display()))?;
    let validation = config.validate();
    if !validation.is_valid() {
        return Err(format!(
            "{}: configuration validation failed",
            config_path.display()
        ));
    }

    let (database_path, busy_timeout_ms) = match &config.storage {
        StorageConfig::Sqlite {
            path,
            busy_timeout_ms,
        } => (path, *busy_timeout_ms),
        StorageConfig::Memory => {
            return Err(concat!(
                "worker self-check requires persistent SQLite storage; ",
                "configure SQLite and run the storage init command first."
            )
            .to_owned());
        }
    };

    // Existing-only open: a worker must never silently create a missing database.
    let store = Arc::new(
        SqliteStore::open_existing_with_options(
            database_path,
            SqliteOptions {
                busy_timeout: Duration::from_millis(busy_timeout_ms),
            },
        )
        .map_err(|error| format!("cannot open existing engine database: {error}"))?,
    );
    Storage::health_check(store.as_ref()).map_err(|error| error.to_string())?;

    let clock = SystemClock;
    let now_ms = clock.now_ms();
    // Obtain both OS-random values before writing a new operation to the journal.
    let operation_suffix = random_hex(16)?;
    let lease_token = random_hex(32)?;
    let operation_id = format!("health-{operation_suffix}");
    let idempotency_key = format!("health-check-{operation_suffix}");
    let queue = OperationQueue::new(store.as_ref());
    let queued = queue
        .enqueue(
            EnqueueRequest {
                id: operation_id.clone(),
                scope: LOCAL_SELF_CHECK_SCOPE.to_owned(),
                kind: LOCAL_SELF_CHECK_KIND.to_owned(),
                idempotency_key,
                payload: serde_json::json!({
                    "requested_by": "local_operator_cli"
                }),
                available_at_ms: now_ms,
                max_attempts: 1,
            },
            now_ms,
        )
        .map_err(|error| format!("could not enqueue local health check: {error}"))?;
    if !queued.inserted {
        return Err("unexpected idempotency replay while creating a fresh self-check".to_owned());
    }

    let mut supervisor = OperationSupervisor::new(store.as_ref());
    let grant = register_local_health_module(&mut supervisor, Arc::clone(&store))?;
    let runner = WorkerRunner::new(WorkerRunnerConfig::new(1).map_err(|error| error.to_string())?);
    let worker_id = format!("otya-cli-{}-0", std::process::id());
    // The queue hashes this fresh 32-byte OS-generated token before persistence.
    let workers = [WorkerLease {
        worker_id: &worker_id,
        lease_token: &lease_token,
    }];
    let report = runner
        .run_batch(&supervisor, &grant, &clock, &workers)
        .map_err(|error| format!("local worker batch failed: {error}"))?;

    let mut completed: Option<(Option<serde_json::Value>, u32)> = None;
    for worker_result in report.results() {
        match worker_result.outcome() {
            Ok(TickOutcome::Succeeded(operation)) if operation.id() == operation_id.as_str() => {
                completed = Some((operation.result().cloned(), operation.attempts()));
            }
            Ok(TickOutcome::Failed(operation)) if operation.id() == operation_id.as_str() => {
                return Err(format!(
                    "health check operation {} failed: {}",
                    operation.id(),
                    operation.last_error().unwrap_or("no error detail")
                ));
            }
            Ok(TickOutcome::RetryScheduled(operation))
                if operation.id() == operation_id.as_str() =>
            {
                return Err(format!(
                    "health check operation {} was unexpectedly scheduled for retry",
                    operation.id()
                ));
            }
            Ok(TickOutcome::ShutdownRequested) => {
                return Err(
                    "worker shutdown was requested before the health check completed".to_owned(),
                );
            }
            Err(error) => {
                return Err(format!(
                    "worker {} failed: {error}",
                    worker_result.worker_id()
                ));
            }
            Ok(TickOutcome::Idle)
            | Ok(TickOutcome::Succeeded(_))
            | Ok(TickOutcome::RetryScheduled(_))
            | Ok(TickOutcome::Failed(_)) => {}
        }
    }

    let Some((result, attempts)) = completed else {
        return Err(
            "worker batch finished without claiming the newly queued self-check operation"
                .to_owned(),
        );
    };
    let output = serde_json::json!({
        "status": "succeeded",
        "operation_id": operation_id,
        "scope": LOCAL_SELF_CHECK_SCOPE,
        "kind": LOCAL_SELF_CHECK_KIND,
        "attempts": attempts,
        "storage": {
            "backend": "sqlite",
            "path": database_path.display().to_string()
        },
        "result": result.unwrap_or_else(|| serde_json::json!({})),
        "network": "not_used"
    });

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&output)
                .map_err(|error| format!("could not encode worker result: {error}"))?
        );
    } else {
        println!("Otya Engine local worker self-check completed");
        println!("operation: {operation_id}");
        println!("scope: {LOCAL_SELF_CHECK_SCOPE}");
        println!("storage: {}", database_path.display());
        println!("status: succeeded ({attempts} attempt)");
        println!("network: not used");
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod worker_tests {
    use super::*;

    #[test]
    fn lease_tokens_are_fresh_url_safe_os_random_values() {
        let first = random_hex(32).expect("OS random source should be available");
        let second = random_hex(32).expect("OS random source should be available");

        assert_eq!(first.len(), 64);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn self_check_runs_through_the_durable_sqlite_supervisor_path() {
        let suffix = random_hex(8).expect("OS random source should be available");
        let directory = std::env::temp_dir().join(format!(
            "otya-worker-self-check-{}-{suffix}",
            std::process::id()
        ));
        fs::create_dir(&directory).expect("temporary test directory should be created");

        let database = directory.join("engine.db");
        let config = directory.join("otya-engine.toml");
        let config_text = format!(
            "schema_version = 1\n\n[engine]\nmode = \"embedded\"\n\n[storage]\n\
             backend = \"sqlite\"\npath = {:?}\nbusy_timeout_ms = 5000\n",
            database.display().to_string()
        );
        fs::write(&config, config_text).expect("test config should be written");
        let store = SqliteStore::open_with_options(
            &database,
            SqliteOptions {
                busy_timeout: Duration::from_secs(5),
            },
        )
        .expect("test SQLite database should initialize");
        drop(store);

        let result = worker_self_check(Some(&config), None, true);
        let cleanup = fs::remove_dir_all(&directory);

        assert!(
            cleanup.is_ok(),
            "temporary test directory should be removed"
        );
        assert!(
            result.is_ok(),
            "self-check should queue, claim, execute and persist: {result:?}"
        );
    }
}

#[cfg(target_os = "linux")]
const WORKER_LOCK_FILE: &str = "worker.lock";
#[cfg(target_os = "linux")]
const WORKER_STATUS_FILE: &str = "worker.status";
#[cfg(target_os = "linux")]
const WORKER_STOP_FILE: &str = "worker.stop";

#[cfg(target_os = "linux")]
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct WorkerStatusRecord {
    schema_version: u32,
    pid: u32,
    process_start_ticks: u64,
    started_at_ms: u64,
    last_poll_at_ms: u64,
    poll_interval_ms: u64,
    max_concurrency: usize,
    succeeded: u64,
    retried: u64,
    failed: u64,
}

#[cfg(target_os = "linux")]
struct WorkerStatusGuard {
    state_dir: PathBuf,
}

#[cfg(target_os = "linux")]
impl Drop for WorkerStatusGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.state_dir.join(WORKER_STATUS_FILE));
        let _ = fs::remove_file(self.state_dir.join(WORKER_STOP_FILE));
    }
}

#[cfg(target_os = "linux")]
fn worker_config_path(
    config_file: Option<&Path>,
    instance: Option<&str>,
) -> Result<PathBuf, String> {
    match config_file {
        Some(path) => Ok(path.to_path_buf()),
        None => Ok(discover_engine_paths_for(instance)
            .map_err(|error| error.to_string())?
            .config_dir
            .join(DEFAULT_CONFIG_FILE_NAME)),
    }
}

#[cfg(target_os = "linux")]
fn load_worker_config(file: &Path) -> Result<otya_engine_core::EngineConfig, String> {
    let source = fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let config = parse_config(&source).map_err(|error| format!("{}: {error}", file.display()))?;
    if !config.validate().is_valid() {
        return Err(format!(
            "{}: configuration validation failed",
            file.display()
        ));
    }
    Ok(config)
}

#[cfg(target_os = "linux")]
fn open_worker_store(config: &otya_engine_core::EngineConfig) -> Result<Arc<SqliteStore>, String> {
    let (path, busy_timeout_ms) = match &config.storage {
        StorageConfig::Sqlite {
            path,
            busy_timeout_ms,
        } => (path, *busy_timeout_ms),
        StorageConfig::Memory => {
            return Err(
                "the local worker requires file-backed SQLite storage; select SQLite and initialize it first."
                    .to_owned(),
            );
        }
    };
    let store = SqliteStore::open_existing_with_options(
        path,
        SqliteOptions {
            busy_timeout: Duration::from_millis(busy_timeout_ms),
        },
    )
    .map_err(|error| format!("cannot open existing engine database: {error}"))?;
    Storage::health_check(&store).map_err(|error| error.to_string())?;
    Ok(Arc::new(store))
}

#[cfg(target_os = "linux")]
fn enqueue_health_check(
    config_file: Option<&Path>,
    instance: Option<&str>,
    json: bool,
) -> Result<(), String> {
    let config_path = worker_config_path(config_file, instance)?;
    let config = load_worker_config(&config_path)?;
    let store = open_worker_store(&config)?;
    let suffix = random_hex(16)?;
    let id = format!("health-{suffix}");
    let queue = OperationQueue::new(store.as_ref());
    let now_ms = SystemClock.now_ms();
    let result = queue
        .enqueue(
            EnqueueRequest {
                id: id.clone(),
                scope: LOCAL_SELF_CHECK_SCOPE.to_owned(),
                kind: LOCAL_SELF_CHECK_KIND.to_owned(),
                idempotency_key: format!("health-check-{suffix}"),
                payload: serde_json::json!({"requested_by":"local_operator_cli"}),
                available_at_ms: now_ms,
                max_attempts: 3,
            },
            now_ms,
        )
        .map_err(|error| format!("could not enqueue local health check: {error}"))?;
    if !result.inserted {
        return Err("unexpected idempotency replay while creating a fresh health check".to_owned());
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "status": "queued",
                "operation_id": id,
                "scope": LOCAL_SELF_CHECK_SCOPE,
                "kind": LOCAL_SELF_CHECK_KIND
            }))
            .map_err(|error| format!("could not encode enqueue result: {error}"))?
        );
    } else {
        println!("Queued local worker operation: {id}");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn acquire_worker_lock(state_dir: &Path) -> Result<File, String> {
    let path = state_dir.join(WORKER_LOCK_FILE);
    let fd = open(
        &path,
        OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::from_raw_mode(0o600),
    )
    .map_err(|error| {
        format!(
            "cannot open private worker lock {}: {error}",
            path.display()
        )
    })?;
    let metadata = fstat(&fd)
        .map_err(|error| format!("cannot inspect worker lock {}: {error}", path.display()))?;
    if metadata.st_mode & 0o170000 != 0o100000 {
        return Err(format!(
            "worker lock {} is not a regular file",
            path.display()
        ));
    }
    if u64::from(metadata.st_uid) != geteuid().as_raw() as u64 {
        return Err(format!(
            "worker lock {} is not owned by this operator",
            path.display()
        ));
    }
    fchmod(&fd, Mode::from_raw_mode(0o600))
        .map_err(|error| format!("cannot secure worker lock {}: {error}", path.display()))?;
    let file = File::from(fd);
    fs2::FileExt::try_lock_exclusive(&file).map_err(|error| {
        if error.kind() == std::io::ErrorKind::WouldBlock {
            "another Otya worker already holds the local installation lock".to_owned()
        } else {
            format!("cannot acquire worker lock: {error}")
        }
    })?;
    Ok(file)
}

#[cfg(target_os = "linux")]
fn parse_proc_stat_start_ticks(stat: &str) -> Option<u64> {
    let close = stat.rfind(')')?;
    stat.get(close + 1..)?
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

#[cfg(target_os = "linux")]
fn process_start_ticks(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    parse_proc_stat_start_ticks(&stat)
}

#[cfg(target_os = "linux")]
fn write_worker_status(state_dir: &Path, status: &WorkerStatusRecord) -> Result<(), String> {
    let body = serde_json::to_vec_pretty(status)
        .map_err(|error| format!("could not encode worker status: {error}"))?;
    let temporary_name = format!(".worker.status.{}.{}", status.pid, random_hex(8)?);
    let temporary_path = state_dir.join(&temporary_name);
    otya_engine_core::create_private_file(state_dir, &temporary_name, &body)
        .map_err(|error| format!("cannot write private worker status: {error}"))?;
    let final_path = state_dir.join(WORKER_STATUS_FILE);
    if let Err(error) = fs::rename(&temporary_path, &final_path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(format!("cannot publish worker status: {error}"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn read_worker_status(state_dir: &Path) -> Result<Option<WorkerStatusRecord>, String> {
    let path = state_dir.join(WORKER_STATUS_FILE);
    match fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot inspect worker status: {error}")),
    }
    otya_engine_core::prepare_private_file(state_dir, WORKER_STATUS_FILE)
        .map_err(|error| format!("worker status file is not safe: {error}"))?;
    let source =
        fs::read_to_string(&path).map_err(|error| format!("cannot read worker status: {error}"))?;
    let status = serde_json::from_str(&source)
        .map_err(|error| format!("worker status is invalid: {error}"))?;
    Ok(Some(status))
}

#[cfg(target_os = "linux")]
fn worker_status(instance: Option<&str>, json: bool) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let Some(record) = read_worker_status(&paths.state_dir)? else {
        let output = serde_json::json!({"status":"stopped","instance":paths.instance});
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
            );
        } else {
            println!("Otya worker: stopped");
        }
        return Ok(());
    };
    let alive = process_start_ticks(record.pid) == Some(record.process_start_ticks);
    let state = if alive { "running" } else { "stale_record" };
    let output = serde_json::json!({
        "status": state,
        "pid": record.pid,
        "started_at_ms": record.started_at_ms,
        "last_poll_at_ms": record.last_poll_at_ms,
        "poll_interval_ms": record.poll_interval_ms,
        "max_concurrency": record.max_concurrency,
        "succeeded": record.succeeded,
        "retried": record.retried,
        "failed": record.failed,
        "instance": paths.instance
    });
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&output)
                .map_err(|error| format!("could not encode worker status: {error}"))?
        );
    } else {
        println!("Otya worker: {state}");
        println!("pid: {}", record.pid);
        println!("last poll: {} ms since Unix epoch", record.last_poll_at_ms);
        println!(
            "operations: {} succeeded, {} retried, {} failed",
            record.succeeded, record.retried, record.failed
        );
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn worker_stop(instance: Option<&str>, json: bool) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let Some(record) = read_worker_status(&paths.state_dir)? else {
        let output = serde_json::json!({"status":"stopped"});
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
            );
        } else {
            println!("Otya worker is already stopped.");
        }
        return Ok(());
    };
    if process_start_ticks(record.pid) != Some(record.process_start_ticks) {
        let output = serde_json::json!({"status":"stale_record","stop_requested":false});
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
            );
        } else {
            println!("The worker is not running; its status record is stale.");
        }
        return Ok(());
    }
    let marker = format!("requested_at_ms={}\n", SystemClock.now_ms());
    match otya_engine_core::create_private_file(
        &paths.state_dir,
        WORKER_STOP_FILE,
        marker.as_bytes(),
    ) {
        Ok(_) => {}
        Err(otya_engine_core::SecureFsError::FileAlreadyExists(_)) => {}
        Err(error) => return Err(format!("cannot request worker shutdown: {error}")),
    }
    let output = serde_json::json!({"status":"stop_requested","pid":record.pid});
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&output)
                .map_err(|error| format!("could not encode stop result: {error}"))?
        );
    } else {
        println!(
            "Graceful shutdown requested for Otya worker pid {}",
            record.pid
        );
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn worker_run(
    config_file: Option<&Path>,
    instance: Option<&str>,
    poll_interval_ms: u64,
    max_concurrency: usize,
    once: bool,
    json: bool,
) -> Result<(), String> {
    if !(100..=60_000).contains(&poll_interval_ms) {
        return Err("poll interval must be between 100 and 60000 milliseconds".to_owned());
    }
    if !(1..=64).contains(&max_concurrency) {
        return Err("worker concurrency must be between 1 and 64".to_owned());
    }

    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    otya_engine_core::prepare_engine_directories(&paths)
        .map_err(|error| format!("cannot prepare private worker directories: {error}"))?;
    let _lock = acquire_worker_lock(&paths.state_dir)?;

    let config_path = worker_config_path(config_file, instance)?;
    let config = load_worker_config(&config_path)?;
    let store = open_worker_store(&config)?;
    let clock = SystemClock;
    let mut supervisor = OperationSupervisor::new(store.as_ref());
    let grant = register_local_health_module(&mut supervisor, Arc::clone(&store))?;
    let runner = WorkerRunner::new(
        WorkerRunnerConfig::new(max_concurrency).map_err(|error| error.to_string())?,
    );

    let mut status = WorkerStatusRecord {
        schema_version: 1,
        pid: std::process::id(),
        process_start_ticks: process_start_ticks(std::process::id())
            .ok_or_else(|| "cannot read Linux process start identity from /proc".to_owned())?,
        started_at_ms: clock.now_ms(),
        last_poll_at_ms: 0,
        poll_interval_ms,
        max_concurrency,
        succeeded: 0,
        retried: 0,
        failed: 0,
    };

    let status_guard = if once {
        None
    } else {
        let _ = fs::remove_file(paths.state_dir.join(WORKER_STOP_FILE));
        write_worker_status(&paths.state_dir, &status)?;
        Some(WorkerStatusGuard {
            state_dir: paths.state_dir.clone(),
        })
    };

    let shutdown = runner.shutdown_handle();
    let monitor = if once {
        None
    } else {
        let signal_received = Arc::new(AtomicBool::new(false));
        signal_hook::flag::register(
            signal_hook::consts::signal::SIGINT,
            Arc::clone(&signal_received),
        )
        .map_err(|error| format!("cannot register SIGINT handler: {error}"))?;
        signal_hook::flag::register(
            signal_hook::consts::signal::SIGTERM,
            Arc::clone(&signal_received),
        )
        .map_err(|error| format!("cannot register SIGTERM handler: {error}"))?;

        let shutdown_monitor = shutdown.clone();
        let stop_path = paths.state_dir.join(WORKER_STOP_FILE);
        Some(thread::spawn(move || {
            while !shutdown_monitor.is_requested() {
                if signal_received.load(Ordering::Relaxed) || stop_path.exists() {
                    shutdown_monitor.request_shutdown();
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }))
    };

    let mut final_error = None;
    loop {
        if shutdown.is_requested() {
            break;
        }
        let mut worker_ids = Vec::with_capacity(max_concurrency);
        let mut tokens = Vec::with_capacity(max_concurrency);
        for slot in 0..max_concurrency {
            worker_ids.push(format!("otya-{}-{slot}", std::process::id()));
            match random_hex(32) {
                Ok(token) => tokens.push(token),
                Err(error) => {
                    final_error = Some(error);
                    break;
                }
            }
        }
        if final_error.is_some() {
            break;
        }
        let leases: Vec<WorkerLease<'_>> = worker_ids
            .iter()
            .zip(tokens.iter())
            .map(|(worker_id, lease_token)| WorkerLease {
                worker_id,
                lease_token,
            })
            .collect();

        let batch = match runner.run_batch(&supervisor, &grant, &clock, &leases) {
            Ok(report) => report,
            Err(error) => {
                final_error = Some(format!("worker batch failed: {error}"));
                break;
            }
        };
        status.last_poll_at_ms = clock.now_ms();
        for result in batch.results() {
            match result.outcome() {
                Ok(TickOutcome::Succeeded(_)) => {
                    status.succeeded = status.succeeded.saturating_add(1)
                }
                Ok(TickOutcome::RetryScheduled(_)) => {
                    status.retried = status.retried.saturating_add(1)
                }
                Ok(TickOutcome::Failed(_)) => status.failed = status.failed.saturating_add(1),
                Ok(TickOutcome::Idle | TickOutcome::ShutdownRequested) => {}
                Err(error) => {
                    final_error = Some(format!("worker {} failed: {error}", result.worker_id()));
                    break;
                }
            }
        }
        if final_error.is_some() {
            break;
        }
        if let Some(guard) = &status_guard {
            if let Err(error) = write_worker_status(&guard.state_dir, &status) {
                final_error = Some(error);
                break;
            }
        }
        if once || shutdown.is_requested() {
            break;
        }

        let deadline = Instant::now() + Duration::from_millis(poll_interval_ms);
        while Instant::now() < deadline && !shutdown.is_requested() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            thread::sleep(remaining.min(Duration::from_millis(100)));
        }
    }

    shutdown.request_shutdown();
    if let Some(handle) = monitor {
        handle
            .join()
            .map_err(|_| "worker shutdown monitor panicked".to_owned())?;
    }
    drop(status_guard);

    if let Some(error) = final_error {
        return Err(error);
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "status": if once { "batch_completed" } else { "stopped" },
                "pid": std::process::id(),
                "succeeded": status.succeeded,
                "retried": status.retried,
                "failed": status.failed
            }))
            .map_err(|error| format!("could not encode worker result: {error}"))?
        );
    } else if once {
        println!(
            "Otya worker batch finished: {} succeeded, {} retried, {} failed",
            status.succeeded, status.retried, status.failed
        );
    } else {
        println!("Otya worker stopped gracefully.");
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod service_tests {
    use super::*;

    #[test]
    fn parses_proc_stat_start_ticks_when_command_name_contains_spaces_and_parentheses() {
        let mut fields = vec!["1".to_owned(); 20];
        fields[19] = "987654".to_owned();
        let stat = format!("123 (otya worker (local)) {}", fields.join(" "));
        assert_eq!(parse_proc_stat_start_ticks(&stat), Some(987654));
    }

    #[test]
    fn worker_lock_is_exclusive_and_released_when_file_closes() {
        let suffix = random_hex(8).expect("random suffix should be available");
        let directory =
            std::env::temp_dir().join(format!("otya-worker-lock-{}-{suffix}", std::process::id()));
        fs::create_dir(&directory).expect("temporary directory should be created");

        let first = acquire_worker_lock(&directory).expect("first lock should succeed");
        assert!(
            acquire_worker_lock(&directory).is_err(),
            "a second lock must not start another worker"
        );
        drop(first);
        let second =
            acquire_worker_lock(&directory).expect("lock should be available after release");
        drop(second);

        fs::remove_dir_all(&directory).expect("temporary directory should be removed");
    }
}

fn validate_config(file: &Path, json: bool) -> Result<(), String> {
    let source = fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;

    let config = parse_config(&source).map_err(|error| format!("{}: {error}", file.display()))?;
    let report = config.validate();

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report)
                .map_err(|error| format!("could not encode validation report: {error}"))?
        );
    } else if report.diagnostics.is_empty() {
        println!("configuration valid: {}", file.display());
    } else {
        for diagnostic in &report.diagnostics {
            let level = match diagnostic.severity {
                DiagnosticSeverity::Warning => "warning",
                DiagnosticSeverity::Error => "error",
            };
            println!("[{level}] {}: {}", diagnostic.code, diagnostic.message);
            println!("  next step: {}", diagnostic.remediation);
        }
    }

    if report.is_valid() {
        Ok(())
    } else {
        Err("configuration validation failed".to_owned())
    }
}
