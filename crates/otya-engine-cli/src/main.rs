#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use otya_language::{Bytecode, compile_source, execute};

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
    MODULE_API_VERSION, ModuleError, ModuleHandlerRegistrar, ModuleManifest, ModuleOperation,
    ModuleRegistry, OperationModule, OperatorModuleApproval,
};

#[cfg(target_os = "linux")]
use otya_engine_module_package::{
    InstallLedger, SignedModulePackage, TrustStore, TrustedPublisherRecord, read_package_container,
    verify_package,
};

#[cfg(target_os = "linux")]
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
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
    /// Build and run native Otya .ot programs with the unified toolchain.
    #[command(name = "lang", alias = "language")]
    Lang {
        #[command(subcommand)]
        command: LanguageCommand,
    },
    /// Run an explicit local worker diagnostic through the durable operation journal.
    #[cfg(target_os = "linux")]
    Worker {
        #[command(subcommand)]
        command: WorkerCommand,
    },
    /// Inspect and manage this installation's persistent module approvals.
    #[cfg(target_os = "linux")]
    Modules {
        #[command(subcommand)]
        command: ModulesCommand,
    },
    /// Inspect durable package installation and rollback state.
    #[cfg(target_os = "linux")]
    Packages {
        #[command(subcommand)]
        command: PackageCommand,
    },
    /// Manage publisher keys trusted by this local installation.
    #[cfg(target_os = "linux")]
    Publishers {
        #[command(subcommand)]
        command: PublisherCommand,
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

#[cfg(target_os = "linux")]
#[derive(Debug, Subcommand)]
enum ModulesCommand {
    /// List compiled modules and their persisted operator approvals.
    List {
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Enable a compiled module without granting any additional capabilities.
    Enable {
        module_id: String,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
    /// Disable a module while preserving its recorded capability approvals.
    Disable {
        module_id: String,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
    /// Grant one capability explicitly requested by a compiled module.
    Grant {
        module_id: String,
        #[arg(long, value_name = "CAPABILITY")]
        capability: String,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
    /// Revoke one previously granted capability.
    Revoke {
        module_id: String,
        #[arg(long, value_name = "CAPABILITY")]
        capability: String,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
}

#[cfg(target_os = "linux")]
#[derive(Debug, Subcommand)]
enum PackageCommand {
    /// Install one signed Otya package into a private immutable version directory; does not launch it.
    Install {
        #[arg(long, value_name = "FILE")]
        file: PathBuf,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Verify a signed module manifest and executable using this installation's publisher trust and rollback ledger.
    Verify {
        #[arg(long, value_name = "FILE")]
        manifest: PathBuf,
        #[arg(long, value_name = "FILE")]
        executable: PathBuf,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// List locally recorded installed modules and their anti-rollback release sequence.
    Ledger {
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        /// Create an empty ledger if none exists; never overwrites an existing ledger.
        #[arg(long)]
        initialize: bool,
        #[arg(long)]
        json: bool,
    },
}

#[cfg(target_os = "linux")]
#[derive(Debug, Subcommand)]
enum PublisherCommand {
    /// List publisher verification keys and their revocation status.
    List {
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Explicitly trust a 32-byte Ed25519 public key expressed as 64 hexadecimal characters.
    Trust {
        #[arg(long, value_name = "HEX")]
        public_key: String,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
    /// Revoke a trusted publisher key for this installation.
    Revoke {
        key_id: String,
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
enum LanguageCommand {
    /// Create a new .ot project with an otya.toml manifest and src/main.ot.
    New {
        /// Project name (letters, numbers, hyphens and underscores only).
        name: String,
    },
    /// Type-check an .ot source file or project directory (defaults to current directory).
    Check {
        #[arg(value_name = "PATH", default_value = ".")]
        input: PathBuf,
    },
    /// Compile an .ot source file or project directory to internal development bytecode.
    Build {
        #[arg(value_name = "PATH", default_value = ".")]
        input: PathBuf,
    },
    /// Run an .ot source file, project directory or .otbc development bytecode file.
    Run {
        #[arg(value_name = "PATH", default_value = ".")]
        input: PathBuf,
    },
    /// Show the local language compiler and runtime boundary.
    Doctor,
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
        Command::Lang { command } => run_language_command(command)?,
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
        #[cfg(target_os = "linux")]
        Command::Modules { command } => match command {
            ModulesCommand::List { instance, json } => modules_list(instance.as_deref(), json)?,
            ModulesCommand::Enable {
                module_id,
                instance,
            } => module_set_enabled(&module_id, instance.as_deref(), true)?,
            ModulesCommand::Disable {
                module_id,
                instance,
            } => module_set_enabled(&module_id, instance.as_deref(), false)?,
            ModulesCommand::Grant {
                module_id,
                capability,
                instance,
            } => module_set_capability(&module_id, &capability, instance.as_deref(), true)?,
            ModulesCommand::Revoke {
                module_id,
                capability,
                instance,
            } => module_set_capability(&module_id, &capability, instance.as_deref(), false)?,
        },
        #[cfg(target_os = "linux")]
        Command::Packages { command } => match command {
            PackageCommand::Install {
                file,
                instance,
                json,
            } => package_install(&file, instance.as_deref(), json)?,
            PackageCommand::Verify {
                manifest,
                executable,
                instance,
                json,
            } => package_verify(&manifest, &executable, instance.as_deref(), json)?,
            PackageCommand::Ledger {
                instance,
                initialize,
                json,
            } => package_ledger_list(instance.as_deref(), initialize, json)?,
        },
        #[cfg(target_os = "linux")]
        Command::Publishers { command } => match command {
            PublisherCommand::List { instance, json } => {
                publishers_list(instance.as_deref(), json)?
            }
            PublisherCommand::Trust {
                public_key,
                instance,
            } => publishers_trust(&public_key, instance.as_deref())?,
            PublisherCommand::Revoke { key_id, instance } => {
                publishers_revoke(&key_id, instance.as_deref())?
            }
        },
    }
    Ok(())
}

fn run_language_command(command: LanguageCommand) -> Result<(), String> {
    match command {
        LanguageCommand::New { name } => create_language_project(&name),
        LanguageCommand::Check { input } => {
            let source_path = resolve_language_source(&input)?;
            compile_language_file(&source_path)?;
            println!("Checked {} successfully.", source_path.display());
            Ok(())
        }
        LanguageCommand::Build { input } => {
            let source_path = resolve_language_source(&input)?;
            let bytecode = compile_language_file(&source_path)?;
            let destination = language_output_path(&source_path);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("cannot create build directory: {error}"))?;
            }
            fs::write(&destination, bytecode.serialize())
                .map_err(|error| format!("cannot write bytecode: {error}"))?;
            println!(
                "Built {} -> {}",
                source_path.display(),
                destination.display()
            );
            Ok(())
        }
        LanguageCommand::Run { input } => {
            if input.extension().and_then(|extension| extension.to_str()) == Some("otbc") {
                let source = fs::read_to_string(&input)
                    .map_err(|error| format!("cannot read '{}': {error}", input.display()))?;
                let bytecode = Bytecode::deserialize(&source)?;
                return execute(&bytecode, &mut std::io::stdout().lock());
            }
            let source_path = resolve_language_source(&input)?;
            let bytecode = compile_language_file(&source_path)?;
            execute(&bytecode, &mut std::io::stdout().lock())
        }
        LanguageCommand::Doctor => {
            println!("Otya language toolchain");
            println!("compiler: native .ot compiler embedded in the unified Otya CLI");
            println!("runtime: experimental local Otya bytecode VM");
            println!(
                "host: {} / {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            );
            println!("Engine capability bridge: not implemented in this bootstrap");
            println!("bytecode: OTBC 3 internal development format; not a stable package");
            Ok(())
        }
    }
}

fn resolve_language_source(input: &Path) -> Result<PathBuf, String> {
    if input.is_dir() {
        let candidate = input.join("src").join("main.ot");
        if candidate.is_file() {
            return Ok(candidate);
        }
        return Err(format!(
            "no src/main.ot found in project directory '{}'",
            input.display()
        ));
    }
    if !input.is_file() {
        return Err(format!("source path '{}' does not exist", input.display()));
    }
    if input.extension().and_then(|extension| extension.to_str()) != Some("ot") {
        return Err(format!(
            "expected an .ot source file, got '{}'",
            input.display()
        ));
    }
    Ok(input.to_path_buf())
}

fn compile_language_file(source_path: &Path) -> Result<Bytecode, String> {
    let source = fs::read_to_string(source_path)
        .map_err(|error| format!("cannot read '{}': {error}", source_path.display()))?;
    compile_source(&source).map_err(|diagnostic| {
        format!(
            "{}:{}:{}: {}",
            source_path.display(),
            diagnostic.line,
            diagnostic.column,
            diagnostic.message
        )
    })
}

fn language_output_path(source: &Path) -> PathBuf {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let root = if parent.file_name().and_then(|name| name.to_str()) == Some("src") {
        parent.parent().unwrap_or(parent)
    } else {
        parent
    };
    let stem = source
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("main");
    root.join(".otya")
        .join("build")
        .join(format!("{stem}.otbc"))
}

fn create_language_project(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err("project name must contain only letters, numbers, '-' or '_'".to_string());
    }

    let root = PathBuf::from(name);
    fs::create_dir(&root)
        .map_err(|error| format!("cannot create project '{}': {error}", root.display()))?;
    let creation = (|| {
        fs::create_dir(root.join("src"))
            .map_err(|error| format!("cannot create project source directory: {error}"))?;
        let manifest = format!(
            "format = 1\n\n[package]\nname = \"{}\"\nversion = \"0.1.0\"\nlanguage = \"0.1\"\nsource = \"src/main.ot\"\n",
            name
        );
        fs::write(root.join("otya.toml"), manifest)
            .map_err(|error| format!("cannot write otya.toml: {error}"))?;
        fs::write(
            root.join("src").join("main.ot"),
            "module main;\n\nuse std::io;\n\nfn main() {\n    io::println(\"Hello from Otya!\");\n}\n",
        )
        .map_err(|error| format!("cannot write src/main.ot: {error}"))?;
        Ok(())
    })();

    if let Err(error) = creation {
        let _ = fs::remove_dir_all(&root);
        return Err(error);
    }
    println!("Created Otya project '{}'.", name);
    println!("Next: cd {} && otya lang check", name);
    Ok(())
}

#[cfg(test)]
mod language_cli_tests {
    use super::*;

    #[test]
    fn parses_language_commands_under_the_unified_cli() {
        let cli = Cli::try_parse_from(["otya", "lang", "check", "sample"]).unwrap();
        match cli.command {
            Command::Lang {
                command: LanguageCommand::Check { input },
            } => assert_eq!(input, PathBuf::from("sample")),
            other => panic!("unexpected parsed command: {other:?}"),
        }
    }

    #[test]
    fn accepts_language_as_a_cli_alias() {
        let cli = Cli::try_parse_from(["otya", "language", "doctor"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Lang {
                command: LanguageCommand::Doctor
            }
        ));
    }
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
static HEALTH_MODULE_OPERATIONS: [ModuleOperation; 1] =
    [ModuleOperation::new(LOCAL_SELF_CHECK_KIND, &[])];

#[cfg(target_os = "linux")]
static HEALTH_MODULE_MANIFEST: ModuleManifest = ModuleManifest {
    id: HEALTH_MODULE_ID,
    name: "Otya Local Health",
    version: env!("CARGO_PKG_VERSION"),
    module_api_version: MODULE_API_VERSION,
    operations: &HEALTH_MODULE_OPERATIONS,
};

#[cfg(target_os = "linux")]
const MODULE_POLICY_SCHEMA_VERSION: u32 = 1;
#[cfg(target_os = "linux")]
const PUBLISHER_TRUST_SCHEMA_VERSION: u32 = 1;
#[cfg(target_os = "linux")]
const INSTALL_LEDGER_FILE_NAME: &str = "module-installs.toml";
#[cfg(target_os = "linux")]
const PACKAGE_INSTALL_LOCK_FILE: &str = "package-install.lock";
#[cfg(target_os = "linux")]
const MAX_SIGNED_MODULE_MANIFEST_FILE_BYTES: u64 = 64 * 1024;
#[cfg(target_os = "linux")]
const MAX_INSTALL_LEDGER_FILE_BYTES: u64 = 128 * 1024;
#[cfg(target_os = "linux")]
const PUBLISHER_TRUST_FILE_NAME: &str = "publishers.toml";
#[cfg(target_os = "linux")]
const MAX_PUBLISHER_TRUST_RECORDS: usize = 256;
#[cfg(target_os = "linux")]
const MAX_PUBLISHER_TRUST_FILE_BYTES: u64 = 128 * 1024;
#[cfg(target_os = "linux")]
const MODULE_POLICY_FILE_NAME: &str = "modules.toml";

#[cfg(target_os = "linux")]
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleApprovalRecord {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    granted_capabilities: Vec<String>,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PublisherTrustFile {
    schema_version: u32,
    #[serde(default)]
    publishers: Vec<TrustedPublisherRecord>,
}

#[cfg(target_os = "linux")]
impl Default for PublisherTrustFile {
    fn default() -> Self {
        Self {
            schema_version: PUBLISHER_TRUST_SCHEMA_VERSION,
            publishers: Vec::new(),
        }
    }
}

#[cfg(target_os = "linux")]
#[derive(serde::Serialize)]
struct PublisherInventoryItem {
    key_id: String,
    public_key: String,
    revoked: bool,
}

#[cfg(target_os = "linux")]
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ModulePolicyFile {
    schema_version: u32,
    #[serde(default)]
    modules: std::collections::BTreeMap<String, ModuleApprovalRecord>,
}

#[cfg(target_os = "linux")]
impl Default for ModulePolicyFile {
    fn default() -> Self {
        Self {
            schema_version: MODULE_POLICY_SCHEMA_VERSION,
            modules: std::collections::BTreeMap::new(),
        }
    }
}
#[cfg(target_os = "linux")]
#[derive(serde::Serialize)]
struct ModuleInventoryItem {
    id: String,
    name: Option<String>,
    version: Option<String>,
    available_in_this_build: bool,
    enabled: bool,
    requested_capabilities: Vec<String>,
    granted_capabilities: Vec<String>,
    executable_operations: Vec<String>,
}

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
    approval: OperatorModuleApproval,
) -> Result<ExecutionGrant, String> {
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
fn builtin_module_manifest(module_id: &str) -> Option<&'static ModuleManifest> {
    match module_id {
        HEALTH_MODULE_ID => Some(&HEALTH_MODULE_MANIFEST),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn load_module_policy(directory: &Path) -> Result<ModulePolicyFile, String> {
    let path = directory.join(MODULE_POLICY_FILE_NAME);
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            otya_engine_core::prepare_private_file(directory, MODULE_POLICY_FILE_NAME)
                .map_err(|error| format!("module policy file is not safe: {error}"))?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ModulePolicyFile::default());
        }
        Err(error) => return Err(format!("cannot inspect module policy file: {error}")),
    }

    let source = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read module policy {}: {error}", path.display()))?;
    let policy: ModulePolicyFile = toml::from_str(&source)
        .map_err(|error| format!("module policy {} is invalid: {error}", path.display()))?;
    if policy.schema_version != MODULE_POLICY_SCHEMA_VERSION {
        return Err(format!(
            "module policy schema {} is unsupported; this engine supports schema {}",
            policy.schema_version, MODULE_POLICY_SCHEMA_VERSION
        ));
    }

    for (module_id, record) in &policy.modules {
        OperatorModuleApproval::new(
            module_id,
            record.enabled,
            record.granted_capabilities.iter().cloned(),
        )
        .map_err(|error| format!("invalid approval for module {module_id}: {error}"))?;

        if let Some(manifest) = builtin_module_manifest(module_id) {
            let requested = manifest
                .operations
                .iter()
                .flat_map(|operation| operation.required_capabilities.iter().copied())
                .collect::<std::collections::BTreeSet<_>>();
            if let Some(capability) = record
                .granted_capabilities
                .iter()
                .find(|capability| !requested.contains(capability.as_str()))
            {
                return Err(format!(
                    "module {module_id} has approval for unrequested capability {capability}"
                ));
            }
        }
    }
    Ok(policy)
}

#[cfg(target_os = "linux")]
fn save_module_policy(directory: &Path, policy: &ModulePolicyFile) -> Result<PathBuf, String> {
    if policy.schema_version != MODULE_POLICY_SCHEMA_VERSION {
        return Err("refusing to write an unsupported module policy schema".to_owned());
    }

    for (module_id, record) in &policy.modules {
        OperatorModuleApproval::new(
            module_id,
            record.enabled,
            record.granted_capabilities.iter().cloned(),
        )
        .map_err(|error| format!("invalid approval for module {module_id}: {error}"))?;

        if let Some(manifest) = builtin_module_manifest(module_id) {
            let requested = manifest
                .operations
                .iter()
                .flat_map(|operation| operation.required_capabilities.iter().copied())
                .collect::<std::collections::BTreeSet<_>>();
            if let Some(capability) = record
                .granted_capabilities
                .iter()
                .find(|capability| !requested.contains(capability.as_str()))
            {
                return Err(format!(
                    "refusing approval for unrequested capability {capability} on {module_id}"
                ));
            }
        }
    }

    let serialized = toml::to_string_pretty(policy)
        .map_err(|error| format!("could not serialize module policy: {error}"))?;
    let contents =
        format!("# Otya Engine module approvals. Owner-controlled; mode 0600.\n{serialized}");
    otya_engine_core::replace_private_file(directory, MODULE_POLICY_FILE_NAME, contents.as_bytes())
        .map_err(|error| format!("could not atomically save module approvals: {error}"))
}

#[cfg(target_os = "linux")]
fn load_install_ledger(directory: &Path) -> Result<InstallLedger, String> {
    let path = directory.join(INSTALL_LEDGER_FILE_NAME);
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            otya_engine_core::prepare_private_file(directory, INSTALL_LEDGER_FILE_NAME)
                .map_err(|error| format!("install ledger file is not safe: {error}"))?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(InstallLedger::new());
        }
        Err(error) => return Err(format!("cannot inspect install ledger: {error}")),
    }

    let metadata = fs::metadata(&path)
        .map_err(|error| format!("cannot inspect install ledger size: {error}"))?;
    if metadata.len() > MAX_INSTALL_LEDGER_FILE_BYTES {
        return Err("install ledger exceeds the 128 KiB safety limit".to_owned());
    }
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read install ledger {}: {error}", path.display()))?;
    let ledger: InstallLedger = toml::from_str(&source)
        .map_err(|error| format!("install ledger {} is invalid: {error}", path.display()))?;
    ledger
        .validate_state()
        .map_err(|error| format!("install ledger failed validation: {error}"))?;
    Ok(ledger)
}

#[cfg(target_os = "linux")]
fn save_install_ledger(directory: &Path, ledger: &InstallLedger) -> Result<PathBuf, String> {
    ledger
        .validate_state()
        .map_err(|error| format!("refusing to save invalid install ledger: {error}"))?;
    let serialized = toml::to_string_pretty(ledger)
        .map_err(|error| format!("could not serialize install ledger: {error}"))?;
    if serialized.len() as u64 > MAX_INSTALL_LEDGER_FILE_BYTES {
        return Err("refusing to save install ledger larger than 128 KiB".to_owned());
    }
    let contents = format!(
        "# Otya installed module release ledger. Owner-controlled; mode 0600.\n{serialized}"
    );
    otya_engine_core::replace_private_file(directory, INSTALL_LEDGER_FILE_NAME, contents.as_bytes())
        .map_err(|error| format!("could not atomically save install ledger: {error}"))
}

#[cfg(target_os = "linux")]
fn package_ledger_list(instance: Option<&str>, initialize: bool, json: bool) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let ledger_path = paths.config_dir.join(INSTALL_LEDGER_FILE_NAME);
    if initialize && !ledger_path.exists() {
        otya_engine_core::prepare_engine_config_directory(&paths)
            .map_err(|error| format!("cannot prepare private package ledger directory: {error}"))?;
        save_install_ledger(&paths.config_dir, &InstallLedger::new())?;
    }
    let ledger = load_install_ledger(&paths.config_dir)?;
    let installed = ledger
        .installed_modules()
        .map(|(module_id, release_sequence)| {
            serde_json::json!({
                "module_id": module_id,
                "release_sequence": release_sequence
            })
        })
        .collect::<Vec<_>>();

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "instance": paths.instance,
                "file": ledger_path,
                "installed": installed
            }))
            .map_err(|error| error.to_string())?
        );
    } else {
        println!(
            "Otya installed module ledger (instance: {})",
            paths.instance.as_deref().unwrap_or("default")
        );
        println!(
            "ledger: {}",
            paths.config_dir.join(INSTALL_LEDGER_FILE_NAME).display()
        );
        if installed.is_empty() {
            println!("No installed third-party modules are recorded.");
        } else {
            for item in installed {
                println!(
                    "- {} release sequence {}",
                    item["module_id"].as_str().unwrap_or("invalid"),
                    item["release_sequence"].as_u64().unwrap_or_default()
                );
            }
        }
        println!("This is read-only inventory; verification alone never records an installation.");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
struct PackageStageGuard {
    path: PathBuf,
    published: bool,
}

#[cfg(target_os = "linux")]
impl PackageStageGuard {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            published: false,
        }
    }

    fn mark_published(&mut self) {
        self.published = true;
    }
}

#[cfg(target_os = "linux")]
impl Drop for PackageStageGuard {
    fn drop(&mut self) {
        if !self.published {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(target_os = "linux")]
fn package_install(package_path: &Path, instance: Option<&str>, json: bool) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    otya_engine_core::prepare_engine_directories(&paths).map_err(|error| {
        format!("cannot prepare private package installation directories: {error}")
    })?;
    let _lock = acquire_package_install_lock(&paths.state_dir)?;

    let trust = load_publisher_trust(&paths.config_dir)?;
    let mut ledger = load_install_ledger(&paths.config_dir)?;
    let package_file = File::open(package_path).map_err(|error| {
        format!(
            "cannot open Otya package {}: {error}",
            package_path.display()
        )
    })?;
    let mut archive = read_package_container(package_file)
        .map_err(|error| format!("Otya package container is invalid: {error}"))?;
    let package = archive.package().clone();

    if package.manifest.module_api_version != MODULE_API_VERSION {
        return Err(format!(
            "module {} targets API version {}, but this engine supports version {}",
            package.manifest.module_id, package.manifest.module_api_version, MODULE_API_VERSION
        ));
    }

    let signed_manifest = toml::to_string_pretty(&package)
        .map_err(|error| format!("cannot serialize signed module manifest: {error}"))?;
    if signed_manifest.len() > 64 * 1024 {
        return Err("signed module manifest exceeds the 64 KiB installation limit".to_owned());
    }

    let modules_root = paths.data_dir.join("modules");
    otya_engine_core::prepare_private_directory(&modules_root)
        .map_err(|error| format!("cannot prepare private modules directory: {error}"))?;
    let module_root = modules_root.join(&package.manifest.module_id);
    otya_engine_core::prepare_private_directory(&module_root)
        .map_err(|error| format!("cannot prepare private module directory: {error}"))?;

    let stage_name = format!(".staging-{}", random_hex(16)?);
    let stage_dir = otya_engine_core::create_private_subdirectory(&module_root, &stage_name)
        .map_err(|error| format!("cannot create private module staging directory: {error}"))?;
    let mut stage_guard = PackageStageGuard::new(stage_dir.clone());
    otya_engine_core::create_private_file(&stage_dir, "manifest.toml", signed_manifest.as_bytes())
        .map_err(|error| format!("cannot store signed module manifest in staging: {error}"))?;

    let executable_path = stage_dir.join("module.bin");
    let mut staged_executable =
        otya_engine_core::create_private_executable_file(&stage_dir, "module.bin").map_err(
            |error| format!("cannot create non-executable module staging file: {error}"),
        )?;
    let copied = io::copy(archive.executable_mut(), &mut staged_executable)
        .map_err(|error| format!("cannot stage module executable payload: {error}"))?;
    if copied == 0 {
        return Err("module package contains an empty executable payload".to_owned());
    }
    archive
        .finish()
        .map_err(|error| format!("Otya package container did not end cleanly: {error}"))?;

    staged_executable
        .seek(SeekFrom::Start(0))
        .map_err(|error| {
            format!("cannot rewind staged module executable for verification: {error}")
        })?;
    let verified =
        verify_package(&package, &mut staged_executable, &trust, &ledger).map_err(|error| {
            format!("module package verification failed; nothing was published: {error}")
        })?;
    if verified.manifest().module_api_version != MODULE_API_VERSION {
        return Err("module API compatibility changed during package verification".to_owned());
    }

    otya_engine_core::seal_private_executable_file(&staged_executable, &executable_path)
        .map_err(|error| format!("cannot seal verified module executable: {error}"))?;
    drop(staged_executable);

    if ledger.installed_release(&verified.manifest().module_id)
        == Some(verified.manifest().release_sequence)
    {
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "verified": true,
                    "installed": true,
                    "already_installed": true,
                    "launchable": false,
                    "module_id": verified.manifest().module_id,
                    "release_sequence": verified.manifest().release_sequence
                }))
                .map_err(|error| error.to_string())?
            );
        } else {
            println!(
                "Module {} release {} is already installed; no files were changed.",
                verified.manifest().module_id,
                verified.manifest().release_sequence
            );
        }
        return Ok(());
    }

    ledger
        .record_verified(&verified)
        .map_err(|error| format!("verified module cannot be added to rollback ledger: {error}"))?;
    let ledger_preview = toml::to_string_pretty(&ledger)
        .map_err(|error| format!("cannot preflight rollback ledger update: {error}"))?;
    if ledger_preview.len() as u64 > MAX_INSTALL_LEDGER_FILE_BYTES {
        return Err(
            "rollback ledger would exceed the 128 KiB safety limit; no version was published"
                .to_owned(),
        );
    }

    let manifest_digest = encode_hex(verified.manifest_sha256());
    let executable_digest = encode_hex(&verified.manifest().executable_sha256);
    otya_engine_core::sync_private_directory(&stage_dir)
        .map_err(|error| format!("cannot sync completed module staging directory: {error}"))?;

    let version_name = format!(
        "release-{}-{}",
        verified.manifest().release_sequence,
        &manifest_digest[..16]
    );
    let final_dir = otya_engine_core::publish_private_subdirectory(
        &module_root,
        &stage_name,
        &version_name,
    )
    .map_err(|error| {
        format!(
            "verified module files remain in private staging at {}; version publication failed: {error}",
            stage_dir.display()
        )
    })?;
    stage_guard.mark_published();

    let ledger_path = save_install_ledger(&paths.config_dir, &ledger).map_err(|error| {
        format!(
            "module files were published at {}, but the rollback ledger could not be committed: {error}; the module is not registered as installed",
            final_dir.display()
        )
    })?;

    if json {
        let output = serde_json::json!({
            "verified": true,
            "installed": true,
            "launchable": false,
            "instance": paths.instance,
            "module_id": verified.manifest().module_id,
            "module_version": verified.manifest().module_version,
            "release_sequence": verified.manifest().release_sequence,
            "signing_key_id": verified.signing_key_id(),
            "manifest_sha256": manifest_digest,
            "executable_sha256": executable_digest,
            "install_directory": final_dir,
            "executable": final_dir.join("module.bin"),
            "ledger": ledger_path,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
        );
    } else {
        println!(
            "Installed verified module {} ({})",
            verified.manifest().module_id,
            verified.manifest().module_version
        );
        println!("publisher: {}", verified.signing_key_id());
        println!("release sequence: {}", verified.manifest().release_sequence);
        println!("install directory: {}", final_dir.display());
        println!("rollback ledger: {}", ledger_path.display());
        println!("The package is installed but cannot be launched by this Otya Engine build.");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn package_verify(
    manifest_path: &Path,
    executable_path: &Path,
    instance: Option<&str>,
    json: bool,
) -> Result<(), String> {
    let manifest_file = File::open(manifest_path).map_err(|error| {
        format!(
            "cannot open signed package manifest {}: {error}",
            manifest_path.display()
        )
    })?;
    let mut manifest_source = String::new();
    manifest_file
        .take(MAX_SIGNED_MODULE_MANIFEST_FILE_BYTES + 1)
        .read_to_string(&mut manifest_source)
        .map_err(|error| format!("cannot read signed package manifest: {error}"))?;
    if manifest_source.len() as u64 > MAX_SIGNED_MODULE_MANIFEST_FILE_BYTES {
        return Err("signed package manifest exceeds the 64 KiB safety limit".to_owned());
    }
    let package: SignedModulePackage = toml::from_str(&manifest_source).map_err(|error| {
        format!(
            "signed package manifest {} is invalid: {error}",
            manifest_path.display()
        )
    })?;

    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let trust = load_publisher_trust(&paths.config_dir)?;
    let ledger = load_install_ledger(&paths.config_dir)?;
    let executable = File::open(executable_path).map_err(|error| {
        format!(
            "cannot open module executable {}: {error}",
            executable_path.display()
        )
    })?;
    let verified = verify_package(&package, executable, &trust, &ledger)
        .map_err(|error| format!("module package verification failed: {error}"))?;

    if verified.manifest().module_api_version != MODULE_API_VERSION {
        return Err(format!(
            "module {} targets API version {}, but this engine supports version {}",
            verified.manifest().module_id,
            verified.manifest().module_api_version,
            MODULE_API_VERSION
        ));
    }

    let manifest_sha256 = encode_hex(verified.manifest_sha256());
    let executable_sha256 = encode_hex(&verified.manifest().executable_sha256);
    if json {
        let output = serde_json::json!({
            "verified": true,
            "installed": false,
            "launchable": false,
            "instance": paths.instance,
            "module_id": verified.manifest().module_id,
            "name": verified.manifest().name,
            "module_version": verified.manifest().module_version,
            "release_sequence": verified.manifest().release_sequence,
            "module_api_version": verified.manifest().module_api_version,
            "signing_key_id": verified.signing_key_id(),
            "manifest_sha256": manifest_sha256,
            "executable_sha256": executable_sha256,
            "operations": verified.manifest().operations,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
        );
    } else {
        println!(
            "Verified module package {} ({})",
            verified.manifest().module_id,
            verified.manifest().module_version
        );
        println!("publisher: {}", verified.signing_key_id());
        println!("release sequence: {}", verified.manifest().release_sequence);
        println!("manifest SHA-256: {manifest_sha256}");
        println!("executable SHA-256: {executable_sha256}");
        println!("signature, executable digest, publisher trust and rollback checks: passed");
        println!("This command does not install, enable, launch or execute the module.");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn load_publisher_trust(directory: &Path) -> Result<TrustStore, String> {
    let path = directory.join(PUBLISHER_TRUST_FILE_NAME);
    match fs::symlink_metadata(&path) {
        Ok(_) => {
            otya_engine_core::prepare_private_file(directory, PUBLISHER_TRUST_FILE_NAME)
                .map_err(|error| format!("publisher trust file is not safe: {error}"))?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(TrustStore::new());
        }
        Err(error) => {
            return Err(format!("cannot inspect publisher trust file: {error}"));
        }
    }

    let metadata = fs::metadata(&path)
        .map_err(|error| format!("cannot inspect publisher trust file size: {error}"))?;
    if metadata.len() > MAX_PUBLISHER_TRUST_FILE_BYTES {
        return Err("publisher trust file exceeds the 128 KiB safety limit".to_owned());
    }

    let source = fs::read_to_string(&path).map_err(|error| {
        format!(
            "cannot read publisher trust file {}: {error}",
            path.display()
        )
    })?;
    let file: PublisherTrustFile = toml::from_str(&source).map_err(|error| {
        format!(
            "publisher trust file {} is invalid: {error}",
            path.display()
        )
    })?;
    if file.schema_version != PUBLISHER_TRUST_SCHEMA_VERSION {
        return Err(format!(
            "publisher trust schema {} is unsupported; this engine supports schema {}",
            file.schema_version, PUBLISHER_TRUST_SCHEMA_VERSION
        ));
    }
    if file.publishers.len() > MAX_PUBLISHER_TRUST_RECORDS {
        return Err(format!(
            "publisher trust file contains more than {MAX_PUBLISHER_TRUST_RECORDS} keys"
        ));
    }

    let mut trust = TrustStore::new();
    for record in file.publishers {
        let key_id = record.key_id.clone();
        trust
            .import_record(record)
            .map_err(|error| format!("invalid publisher record {key_id}: {error}"))?;
    }
    Ok(trust)
}

#[cfg(target_os = "linux")]
fn save_publisher_trust(directory: &Path, trust: &TrustStore) -> Result<PathBuf, String> {
    let publishers = trust.records().cloned().collect::<Vec<_>>();
    if publishers.len() > MAX_PUBLISHER_TRUST_RECORDS {
        return Err(format!(
            "refusing to save more than {MAX_PUBLISHER_TRUST_RECORDS} publisher keys"
        ));
    }
    let file = PublisherTrustFile {
        schema_version: PUBLISHER_TRUST_SCHEMA_VERSION,
        publishers,
    };
    let serialized = toml::to_string_pretty(&file)
        .map_err(|error| format!("could not serialize publisher trust file: {error}"))?;
    let contents =
        format!("# Otya Engine trusted publisher keys. Owner-controlled; mode 0600.\n{serialized}");
    otya_engine_core::replace_private_file(
        directory,
        PUBLISHER_TRUST_FILE_NAME,
        contents.as_bytes(),
    )
    .map_err(|error| format!("could not atomically save publisher trust: {error}"))
}

#[cfg(target_os = "linux")]
fn parse_public_key_hex(value: &str) -> Result<[u8; 32], String> {
    if value.len() != 64 || !value.is_ascii() {
        return Err(
            "Ed25519 public key must be exactly 64 ASCII hexadecimal characters".to_owned(),
        );
    }

    let mut public_key = [0_u8; 32];
    for (index, pair) in value.as_bytes().chunks_exact(2).enumerate() {
        let high = hex_nibble(pair[0])
            .ok_or_else(|| "Ed25519 public key contains a non-hexadecimal character".to_owned())?;
        let low = hex_nibble(pair[1])
            .ok_or_else(|| "Ed25519 public key contains a non-hexadecimal character".to_owned())?;
        public_key[index] = (high << 4) | low;
    }
    Ok(public_key)
}

#[cfg(target_os = "linux")]
fn hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn encode_hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        output.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        output.push(char::from(b"0123456789abcdef"[(byte & 0x0f) as usize]));
    }
    output
}

#[cfg(target_os = "linux")]
fn publishers_list(instance: Option<&str>, json: bool) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let trust = load_publisher_trust(&paths.config_dir)?;
    let publishers = trust
        .records()
        .map(|record| PublisherInventoryItem {
            key_id: record.key_id.clone(),
            public_key: encode_hex(&record.public_key),
            revoked: record.revoked,
        })
        .collect::<Vec<_>>();

    if json {
        let output = serde_json::json!({
            "instance": paths.instance,
            "file": paths.config_dir.join(PUBLISHER_TRUST_FILE_NAME),
            "schema_version": PUBLISHER_TRUST_SCHEMA_VERSION,
            "publishers": publishers,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
        );
    } else {
        println!(
            "Otya trusted publishers (instance: {})",
            paths.instance.as_deref().unwrap_or("default")
        );
        println!(
            "trust file: {}",
            paths.config_dir.join(PUBLISHER_TRUST_FILE_NAME).display()
        );
        if publishers.is_empty() {
            println!("No publisher keys are trusted.");
        } else {
            for publisher in publishers {
                println!(
                    "- {} [{}]",
                    publisher.key_id,
                    if publisher.revoked {
                        "revoked"
                    } else {
                        "trusted"
                    }
                );
                println!("  public key: {}", publisher.public_key);
            }
        }
        println!("Publisher trust does not enable a module or grant capabilities.");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn publishers_trust(public_key_hex: &str, instance: Option<&str>) -> Result<(), String> {
    let public_key = parse_public_key_hex(public_key_hex)?;
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let mut trust = load_publisher_trust(&paths.config_dir)?;
    let key_id = trust
        .trust_publisher(public_key)
        .map_err(|error| error.to_string())?;

    otya_engine_core::prepare_engine_config_directory(&paths)
        .map_err(|error| format!("cannot prepare private publisher trust directory: {error}"))?;
    let file = save_publisher_trust(&paths.config_dir, &trust)?;

    println!("Trusted publisher {key_id} for this Otya installation.");
    println!("trust file: {}", file.display());
    println!("This does not enable a module or grant any module capabilities.");
    Ok(())
}

#[cfg(target_os = "linux")]
fn publishers_revoke(key_id: &str, instance: Option<&str>) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let mut trust = load_publisher_trust(&paths.config_dir)?;
    trust
        .revoke_publisher(key_id)
        .map_err(|error| error.to_string())?;

    otya_engine_core::prepare_engine_config_directory(&paths)
        .map_err(|error| format!("cannot prepare private publisher trust directory: {error}"))?;
    let file = save_publisher_trust(&paths.config_dir, &trust)?;

    println!("Revoked publisher {key_id} for this Otya installation.");
    println!("trust file: {}", file.display());
    println!("Future package verification with this publisher key will fail closed.");
    Ok(())
}

#[cfg(target_os = "linux")]
fn load_health_module_approval(directory: &Path) -> Result<OperatorModuleApproval, String> {
    let policy = load_module_policy(directory)?;
    let record = policy
        .modules
        .get(HEALTH_MODULE_ID)
        .cloned()
        .unwrap_or_default();

    if !record.enabled {
        return Err(format!(
            "module {HEALTH_MODULE_ID} is disabled for this installation; explicitly enable it with the command: otya modules enable {HEALTH_MODULE_ID}"
        ));
    }

    let operation = HEALTH_MODULE_OPERATIONS
        .iter()
        .find(|operation| operation.kind == LOCAL_SELF_CHECK_KIND)
        .ok_or_else(|| "local health module manifest is missing its health operation".to_owned())?;
    if let Some(required) = operation.required_capabilities.iter().find(|capability| {
        !record
            .granted_capabilities
            .iter()
            .any(|grant| grant.as_str() == **capability)
    }) {
        return Err(format!(
            "module {HEALTH_MODULE_ID} is missing required capability approval {required}"
        ));
    }

    OperatorModuleApproval::new(HEALTH_MODULE_ID, true, record.granted_capabilities)
        .map_err(|error| format!("invalid local health module approval: {error}"))
}

#[cfg(target_os = "linux")]
fn modules_list(instance: Option<&str>, json: bool) -> Result<(), String> {
    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let policy = load_module_policy(&paths.config_dir)?;
    let health = policy
        .modules
        .get(HEALTH_MODULE_ID)
        .cloned()
        .unwrap_or_default();
    let requested = HEALTH_MODULE_OPERATIONS
        .iter()
        .flat_map(|operation| {
            operation
                .required_capabilities
                .iter()
                .map(|capability| (*capability).to_owned())
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let executable_operations = if health.enabled
        && HEALTH_MODULE_OPERATIONS.iter().all(|operation| {
            operation.required_capabilities.iter().all(|capability| {
                health
                    .granted_capabilities
                    .iter()
                    .any(|grant| grant.as_str() == *capability)
            })
        }) {
        HEALTH_MODULE_OPERATIONS
            .iter()
            .map(|operation| operation.kind.to_owned())
            .collect()
    } else {
        Vec::new()
    };

    let mut inventory = vec![ModuleInventoryItem {
        id: HEALTH_MODULE_ID.to_owned(),
        name: Some(HEALTH_MODULE_MANIFEST.name.to_owned()),
        version: Some(HEALTH_MODULE_MANIFEST.version.to_owned()),
        available_in_this_build: true,
        enabled: health.enabled,
        requested_capabilities: requested,
        granted_capabilities: health.granted_capabilities,
        executable_operations,
    }];
    for (id, approval) in &policy.modules {
        if id != HEALTH_MODULE_ID {
            inventory.push(ModuleInventoryItem {
                id: id.clone(),
                name: None,
                version: None,
                available_in_this_build: false,
                enabled: approval.enabled,
                requested_capabilities: Vec::new(),
                granted_capabilities: approval.granted_capabilities.clone(),
                executable_operations: Vec::new(),
            });
        }
    }

    if json {
        let output = serde_json::json!({
            "instance": paths.instance,
            "policy_file": paths.config_dir.join(MODULE_POLICY_FILE_NAME),
            "schema_version": MODULE_POLICY_SCHEMA_VERSION,
            "modules": inventory,
            "dynamic_loading": false
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
        );
    } else {
        println!(
            "Otya module inventory (instance: {})",
            paths.instance.as_deref().unwrap_or("default")
        );
        println!(
            "policy: {}",
            paths.config_dir.join(MODULE_POLICY_FILE_NAME).display()
        );

        for module in inventory {
            let availability = if module.available_in_this_build {
                "compiled in"
            } else {
                "not installed in this build; not loaded"
            };
            println!("- {} ({availability})", module.id);
            if let Some(name) = module.name {
                println!("  name: {name}");
            }
            if let Some(version) = module.version {
                println!("  version: {version}");
            }
            println!(
                "  approval: {}",
                if module.enabled {
                    "enabled"
                } else {
                    "disabled"
                }
            );
            println!(
                "  requested capabilities: {}",
                if module.requested_capabilities.is_empty() {
                    "none".to_owned()
                } else {
                    module.requested_capabilities.join(", ")
                }
            );
            println!(
                "  granted capabilities: {}",
                if module.granted_capabilities.is_empty() {
                    "none".to_owned()
                } else {
                    module.granted_capabilities.join(", ")
                }
            );
            println!(
                "  executable operations: {}",
                if module.executable_operations.is_empty() {
                    "none".to_owned()
                } else {
                    module.executable_operations.join(", ")
                }
            );
        }
        println!(
            "Dynamic third-party loading: unavailable; configured-only entries are not executable."
        );
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn module_set_enabled(
    module_id: &str,
    instance: Option<&str>,
    enabled: bool,
) -> Result<(), String> {
    if builtin_module_manifest(module_id).is_none() {
        return Err(format!(
            "module {module_id} is not compiled into this Otya Engine build"
        ));
    }

    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let mut policy = load_module_policy(&paths.config_dir)?;
    policy
        .modules
        .entry(module_id.to_owned())
        .or_default()
        .enabled = enabled;
    otya_engine_core::prepare_engine_config_directory(&paths)
        .map_err(|error| format!("cannot prepare private module policy directory: {error}"))?;
    save_module_policy(&paths.config_dir, &policy)?;

    println!(
        "Module {module_id}: {}",
        if enabled { "enabled" } else { "disabled" }
    );
    println!(
        "Existing capability approvals were {}.",
        if enabled {
            "preserved; no new capabilities were granted"
        } else {
            "preserved but are inactive while disabled"
        }
    );
    if !enabled {
        worker_stop(instance, false)?;
        println!("A running worker was asked to stop so the disabled policy takes effect.");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn module_set_capability(
    module_id: &str,
    capability: &str,
    instance: Option<&str>,
    grant: bool,
) -> Result<(), String> {
    let manifest = builtin_module_manifest(module_id)
        .ok_or_else(|| format!("module {module_id} is not compiled into this Otya Engine build"))?;
    let requested = manifest
        .operations
        .iter()
        .any(|operation| operation.required_capabilities.contains(&capability));
    if !requested {
        return Err(format!(
            "module {module_id} did not request capability {capability}; Otya will not grant it"
        ));
    }

    let paths = discover_engine_paths_for(instance).map_err(|error| error.to_string())?;
    let mut policy = load_module_policy(&paths.config_dir)?;
    let record = policy.modules.entry(module_id.to_owned()).or_default();
    if grant {
        if !record
            .granted_capabilities
            .iter()
            .any(|item| item == capability)
        {
            record.granted_capabilities.push(capability.to_owned());
            record.granted_capabilities.sort();
        }
    } else {
        record
            .granted_capabilities
            .retain(|item| item != capability);
    }
    let remains_enabled = record.enabled;
    otya_engine_core::prepare_engine_config_directory(&paths)
        .map_err(|error| format!("cannot prepare private module policy directory: {error}"))?;
    save_module_policy(&paths.config_dir, &policy)?;

    println!(
        "Capability {capability}: {} for {module_id}.",
        if grant { "granted" } else { "revoked" }
    );
    if !remains_enabled {
        println!(
            "The module remains disabled; changing a capability never enables it automatically."
        );
    }
    if !grant {
        worker_stop(instance, false)?;
        println!(
            "A running worker was asked to stop so the revoked capability cannot remain active in its current process."
        );
    }
    Ok(())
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
    let policy_dir = discover_engine_paths_for(instance)
        .map_err(|error| error.to_string())?
        .config_dir;
    let module_approval = load_health_module_approval(&policy_dir)?;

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
    let grant = register_local_health_module(&mut supervisor, Arc::clone(&store), module_approval)?;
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
mod module_policy_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn module_approvals_persist_and_remain_owner_only() {
        if geteuid().is_root() {
            return;
        }
        let nonce = random_hex(8).expect("OS randomness should be available");
        let directory = std::env::temp_dir().join(format!("otya-module-policy-{nonce}"));
        fs::create_dir(&directory).expect("test directory should be created");
        let mut policy = ModulePolicyFile::default();
        policy.modules.insert(
            HEALTH_MODULE_ID.to_owned(),
            ModuleApprovalRecord {
                enabled: true,
                granted_capabilities: Vec::new(),
            },
        );
        let path = save_module_policy(&directory, &policy).expect("policy should save atomically");
        let loaded = load_module_policy(&directory).expect("policy should reload");
        assert!(
            loaded
                .modules
                .get(HEALTH_MODULE_ID)
                .expect("health approval")
                .enabled
        );
        assert_eq!(
            fs::metadata(&path)
                .expect("policy metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        fs::remove_dir_all(directory).expect("test directory should be removed");
    }

    #[test]
    fn module_policy_rejects_capabilities_not_requested_by_manifest() {
        let mut policy = ModulePolicyFile::default();
        policy.modules.insert(
            HEALTH_MODULE_ID.to_owned(),
            ModuleApprovalRecord {
                enabled: true,
                granted_capabilities: vec!["payments.transfer".to_owned()],
            },
        );
        let error = save_module_policy(Path::new("/tmp"), &policy)
            .expect_err("unrequested capability must be rejected before writing");
        assert!(error.contains("unrequested capability"));
    }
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
        if geteuid().is_root() {
            return;
        }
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
        let instance = format!("worker-test-{suffix}");
        let paths =
            discover_engine_paths_for(Some(&instance)).expect("test instance paths should resolve");
        otya_engine_core::prepare_engine_config_directory(&paths)
            .expect("test instance config directory should be private");
        let mut policy = ModulePolicyFile::default();
        policy.modules.insert(
            HEALTH_MODULE_ID.to_owned(),
            ModuleApprovalRecord {
                enabled: true,
                granted_capabilities: Vec::new(),
            },
        );
        save_module_policy(&paths.config_dir, &policy)
            .expect("test module policy should be saved for this instance");
        let store = SqliteStore::open_with_options(
            &database,
            SqliteOptions {
                busy_timeout: Duration::from_secs(5),
            },
        )
        .expect("test SQLite database should initialize");
        drop(store);

        let result = worker_self_check(Some(&config), Some(&instance), true);
        let cleanup_instance = fs::remove_dir_all(&paths.config_dir);
        let cleanup = fs::remove_dir_all(&directory);

        assert!(
            cleanup_instance.is_ok(),
            "temporary instance config directory should be removed"
        );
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
    let policy_dir = discover_engine_paths_for(instance)
        .map_err(|error| error.to_string())?
        .config_dir;
    let _module_approval = load_health_module_approval(&policy_dir)?;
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
fn acquire_package_install_lock(state_dir: &Path) -> Result<File, String> {
    let path = state_dir.join(PACKAGE_INSTALL_LOCK_FILE);
    let fd = open(
        &path,
        OFlags::RDWR | OFlags::CREATE | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::from_raw_mode(0o600),
    )
    .map_err(|error| {
        format!(
            "cannot open private package installation lock {}: {error}",
            path.display()
        )
    })?;
    let metadata = fstat(&fd).map_err(|error| {
        format!(
            "cannot inspect package installation lock {}: {error}",
            path.display()
        )
    })?;
    if metadata.st_mode & 0o170000 != 0o100000
        || u64::from(metadata.st_uid) != geteuid().as_raw() as u64
    {
        return Err(format!(
            "package installation lock {} is not a regular file owned by this operator",
            path.display()
        ));
    }
    fchmod(&fd, Mode::from_raw_mode(0o600)).map_err(|error| {
        format!(
            "cannot secure package installation lock {}: {error}",
            path.display()
        )
    })?;
    let file = File::from(fd);
    fs2::FileExt::try_lock_exclusive(&file).map_err(|error| {
        if error.kind() == std::io::ErrorKind::WouldBlock {
            "another Otya package installation is already running for this installation".to_owned()
        } else {
            format!("cannot acquire package installation lock: {error}")
        }
    })?;
    Ok(file)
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
    let policy_dir = discover_engine_paths_for(instance)
        .map_err(|error| error.to_string())?
        .config_dir;
    let module_approval = load_health_module_approval(&policy_dir)?;
    let store = open_worker_store(&config)?;
    let clock = SystemClock;
    let mut supervisor = OperationSupervisor::new(store.as_ref());
    let grant = register_local_health_module(&mut supervisor, Arc::clone(&store), module_approval)?;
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
mod publisher_trust_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const TEST_PUBLIC_KEY: &str =
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";

    fn private_temp_directory(label: &str) -> PathBuf {
        let suffix = random_hex(8).expect("random suffix");
        let path = std::env::temp_dir().join(format!(
            "otya-publisher-trust-{label}-{}-{suffix}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create temp directory");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
            .expect("set private directory mode");
        path
    }

    #[test]
    fn install_ledger_round_trips_atomically_with_private_permissions() {
        let directory = private_temp_directory("ledger");
        let ledger = InstallLedger::new();
        let file = save_install_ledger(&directory, &ledger).expect("save ledger");
        assert_eq!(
            fs::metadata(&file)
                .expect("ledger metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        let loaded = load_install_ledger(&directory).expect("reload ledger");
        assert_eq!(loaded.installed_modules().count(), 0);
        fs::remove_dir_all(directory).expect("remove temp directory");
    }

    #[test]
    fn install_ledger_rejects_symlink_targets() {
        use std::os::unix::fs::symlink;
        let directory = private_temp_directory("ledger-symlink");
        let outside = directory.with_extension("outside");
        fs::write(&outside, "not an Otya ledger").expect("create outside target");
        symlink(&outside, directory.join(INSTALL_LEDGER_FILE_NAME)).expect("create symlink");
        assert!(load_install_ledger(&directory).is_err());
        fs::remove_dir_all(&directory).expect("remove temp directory");
        fs::remove_file(outside).expect("remove outside target");
    }

    #[test]
    fn parses_public_ed25519_key_and_rejects_bad_hex() {
        let key = parse_public_key_hex(TEST_PUBLIC_KEY).expect("valid public key");
        assert_eq!(encode_hex(&key), TEST_PUBLIC_KEY);
        assert!(parse_public_key_hex("abcd").is_err());
        assert!(parse_public_key_hex(&"z".repeat(64)).is_err());
    }

    #[test]
    fn publisher_trust_persists_privately_and_revocation_survives_reload() {
        let directory = private_temp_directory("roundtrip");
        let public_key = parse_public_key_hex(TEST_PUBLIC_KEY).expect("valid public key");
        let mut trust = TrustStore::new();
        let key_id = trust.trust_publisher(public_key).expect("trust key");

        let file = save_publisher_trust(&directory, &trust).expect("save trust file");
        assert_eq!(
            fs::metadata(&file)
                .expect("publisher file metadata")
                .permissions()
                .mode()
                & 0o777,
            0o600
        );

        let loaded = load_publisher_trust(&directory).expect("load trust file");
        assert_eq!(loaded.records().count(), 1);
        assert_eq!(loaded.records().next().expect("key").key_id, key_id);

        let mut revoked = loaded;
        revoked.revoke_publisher(&key_id).expect("revoke publisher");
        save_publisher_trust(&directory, &revoked).expect("save revoked key");

        let reloaded = load_publisher_trust(&directory).expect("reload revoked trust");
        assert!(reloaded.records().next().expect("revoked key").revoked);

        fs::remove_dir_all(directory).expect("remove temp directory");
    }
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
