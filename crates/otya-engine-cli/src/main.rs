#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, Subcommand, ValueEnum};

#[cfg(target_os = "linux")]
mod local_service;
use otya_engine_cloudflare::{CloudflareApiToken, CloudflareClient, CloudflareTokenVerifier};
use otya_engine_core::{
    DiagnosticSeverity, StorageConfig, discover_engine_paths_for, parse_config,
};
use otya_engine_deploy::{
    DeploymentManifest, DistributionManifest, Environment, Inventory, build_plan,
};

#[cfg(target_os = "linux")]
use otya_engine_core::{DEFAULT_CONFIG_FILE_NAME, starter_config_toml};

#[cfg(target_os = "linux")]
use otya_engine_core::Storage;

#[cfg(target_os = "linux")]
use otya_engine_storage_sqlite::{SqliteOptions, SqliteStore};

#[cfg(target_os = "linux")]
use std::time::Duration;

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
    /// Validate a customer-owned application deployment manifest.
    Manifest {
        #[command(subcommand)]
        command: ManifestCommand,
    },
    /// Validate an installable Otya product distribution manifest.
    Distribution {
        #[command(subcommand)]
        command: DistributionCommand,
    },
    /// Preview resource changes against an explicit inventory snapshot.
    Deploy {
        #[command(subcommand)]
        command: DeployCommand,
    },
    /// Read-only connection checks for supported infrastructure providers.
    Cloudflare {
        #[command(subcommand)]
        command: CloudflareCommand,
    },
    /// Run or inspect the current operator's local control socket.
    Service {
        #[command(subcommand)]
        command: ServiceCommand,
    },
    /// Initialize or check an operator-owned local storage backend.
    Storage {
        #[command(subcommand)]
        command: StorageCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ServiceCommand {
    /// Run the foreground owner-only Linux Unix-domain socket service.
    Run {
        /// Use an independent local installation namespace.
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
    },
    /// Check whether the owner-only local control service is responding.
    Status {
        /// Use an independent local installation namespace.
        #[arg(long, value_name = "NAME")]
        instance: Option<String>,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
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

#[derive(Debug, Subcommand)]
enum ManifestCommand {
    /// Parse and validate a provider deployment manifest.
    Check {
        /// Path to the provider deployment manifest.
        #[arg(long, value_name = "FILE")]
        file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum DistributionCommand {
    /// Parse and validate a product package manifest. This does not install the package.
    Check {
        /// Path to the product distribution manifest.
        #[arg(long, value_name = "FILE")]
        file: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum DeployCommand {
    /// Compare declared resources with an explicit inventory snapshot. This never mutates infrastructure.
    Plan {
        /// Application deployment manifest.
        #[arg(long, value_name = "FILE")]
        manifest: PathBuf,
        /// Inventory JSON captured for the same Cloudflare account and environment.
        #[arg(long, value_name = "FILE")]
        inventory: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum CloudflareCommand {
    /// Verify an API token using a hidden prompt. The token is never saved.
    VerifyToken,
    /// List Cloudflare accounts visible to the supplied token (read-only).
    Accounts,
    /// Print read-only resource inventory and per-service permission coverage.
    Inventory {
        /// Explicit customer Cloudflare account ID.
        #[arg(long, value_name = "ACCOUNT_ID")]
        account_id: String,
        /// Target application environment.
        #[arg(long, value_enum, default_value_t = CliEnvironment::Development)]
        environment: CliEnvironment,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliEnvironment {
    Development,
    Staging,
    Production,
}

impl From<CliEnvironment> for Environment {
    fn from(value: CliEnvironment) -> Self {
        match value {
            CliEnvironment::Development => Self::Development,
            CliEnvironment::Staging => Self::Staging,
            CliEnvironment::Production => Self::Production,
        }
    }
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

fn prompt_cloudflare_token() -> Result<String, String> {
    rpassword::prompt_password("Cloudflare API token (input hidden; not saved): ")
        .map_err(|error| format!("could not read token from terminal: {error}"))
}

fn connect_cloudflare() -> Result<CloudflareClient, String> {
    let token =
        CloudflareApiToken::new(prompt_cloudflare_token()?).map_err(|error| error.to_string())?;
    let client = CloudflareClient::new(token).map_err(|error| error.to_string())?;
    client.verify_token().map_err(|error| error.to_string())?;
    Ok(client)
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
        Command::Manifest { command } => match command {
            ManifestCommand::Check { file } => {
                let content = fs::read_to_string(&file)
                    .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
                let manifest = DeploymentManifest::from_toml(&content)
                    .map_err(|error| format!("{}: {error}", file.display()))?;
                println!(
                    "Manifest valid: {} {} ({}) — {} resources, {} secret references",
                    manifest.application.name,
                    manifest.application.version,
                    manifest.application.id,
                    manifest.resources.len(),
                    manifest.secrets.len()
                );
            }
        },
        Command::Distribution { command } => match command {
            DistributionCommand::Check { file } => {
                let content = fs::read_to_string(&file)
                    .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
                let manifest = DistributionManifest::from_toml(&content)
                    .map_err(|error| format!("{}: {error}", file.display()))?;
                println!(
                    "Distribution valid: {} {} ({}) — {:?}, {} components, {} host targets",
                    manifest.distribution.name,
                    manifest.distribution.version,
                    manifest.distribution.id,
                    manifest.distribution.kind,
                    manifest.distribution.components.len(),
                    manifest.distribution.targets.len()
                );
                println!(
                    "Engine API: {} | release channel: {:?}",
                    manifest.distribution.engine_api, manifest.distribution.release_channel
                );
                println!(
                    "Artifact digest metadata valid; signature verification and installation are not performed by this command."
                );
            }
        },
        Command::Deploy { command } => match command {
            DeployCommand::Plan {
                manifest,
                inventory,
            } => {
                let manifest_content = fs::read_to_string(&manifest)
                    .map_err(|error| format!("cannot read {}: {error}", manifest.display()))?;
                let manifest_value = DeploymentManifest::from_toml(&manifest_content)
                    .map_err(|error| format!("{}: {error}", manifest.display()))?;
                let inventory_content = fs::read_to_string(&inventory)
                    .map_err(|error| format!("cannot read {}: {error}", inventory.display()))?;
                let inventory_value: Inventory =
                    serde_json::from_str(&inventory_content).map_err(|error| {
                        format!("{}: invalid inventory JSON: {error}", inventory.display())
                    })?;
                let plan = build_plan(&manifest_value, &inventory_value)
                    .map_err(|error| error.to_string())?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&plan)
                        .map_err(|error| format!("could not encode deployment plan: {error}"))?
                );
                if !plan.conflicts_resolved {
                    eprintln!("plan contains resource conflicts; it must not be applied");
                } else if plan.approval_required {
                    eprintln!("customer approval is required before any future apply operation");
                }
                eprintln!(
                    "apply is disabled in this release; this command only prints a non-destructive preview."
                );
            }
        },
        Command::Cloudflare { command } => match command {
            CloudflareCommand::VerifyToken => {
                let input = prompt_cloudflare_token()?;
                let token = CloudflareApiToken::new(input).map_err(|error| error.to_string())?;
                let verifier = CloudflareTokenVerifier::new().map_err(|error| error.to_string())?;
                let result = verifier.verify(&token).map_err(|error| error.to_string())?;

                println!("Cloudflare API token is active.");
                println!("Token identifier: {}", result.id);
                if let Some(expires_on) = result.expires_on {
                    println!("Expires on: {expires_on}");
                }
                println!(
                    "This check verifies token status only. Account and resource permissions are not yet checked."
                );
            }
            CloudflareCommand::Accounts => {
                let client = connect_cloudflare()?;
                let accounts = client.list_accounts().map_err(|error| error.to_string())?;
                if accounts.is_empty() {
                    println!("No Cloudflare accounts were returned for this token.");
                } else {
                    println!("Cloudflare accounts visible to this token:");
                    for account in accounts {
                        println!("{}  {}", account.id, account.name);
                    }
                }
                println!("Read-only account discovery; no Cloudflare resources were changed.");
            }
            CloudflareCommand::Inventory {
                account_id,
                environment,
            } => {
                let client = connect_cloudflare()?;
                let inventory = client
                    .inventory(&account_id, environment.into())
                    .map_err(|error| error.to_string())?;

                for coverage in &inventory.coverage {
                    eprintln!(
                        "{:?}: {:?}{}",
                        coverage.kind,
                        coverage.status,
                        coverage
                            .required_permission
                            .as_ref()
                            .map(|permission| format!(" (minimum read permission: {permission})"))
                            .unwrap_or_default()
                    );
                }

                println!(
                    "{}",
                    serde_json::to_string_pretty(&inventory)
                        .map_err(|error| format!("could not encode inventory: {error}"))?
                );
                eprintln!(
                    "Read-only inventory only. Missing/unsupported coverage blocks creation plans; no resource was changed."
                );
            }
        },
        Command::Service { command } => match command {
            ServiceCommand::Run { instance } => {
                #[cfg(target_os = "linux")]
                {
                    println!("Starting the local owner-only control service.");
                    println!("Transport: Linux Unix-domain socket; no TCP or HTTP listener.");
                    println!("Allowed operations: ping and version.");
                    local_service::run(instance.as_deref())?;
                }
                #[cfg(not(target_os = "linux"))]
                {
                    let _ = instance;
                    return Err(
                        "the local control service is currently supported on Linux only".to_owned(),
                    );
                }
            }
            ServiceCommand::Status { instance, json } => {
                #[cfg(target_os = "linux")]
                {
                    let status = local_service::status(instance.as_deref())?;
                    if json {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&status).map_err(|error| format!(
                                "could not encode service status: {error}"
                            ))?
                        );
                    } else {
                        println!(
                            "Otya Engine local control service: {}",
                            if status.running {
                                "running"
                            } else {
                                "not running"
                            }
                        );
                        println!("socket: {}", status.socket.display());
                        println!("protocol: {}", status.protocol_version);
                    }
                }
                #[cfg(not(target_os = "linux"))]
                {
                    let _ = (instance, json);
                    return Err(
                        "the local control service is currently supported on Linux only".to_owned(),
                    );
                }
            }
        },
        Command::Storage { command } => match command {
            StorageCommand::Init { config, json } => storage_action(&config, true, json)?,
            StorageCommand::Check { config, json } => storage_action(&config, false, json)?,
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
                name: "service",
                status: if cfg!(target_os = "linux") {
                    "available"
                } else {
                    "unsupported"
                },
                detail: if cfg!(target_os = "linux") {
                    "An optional owner-only local control socket is available; it is not a product workload supervisor.".to_owned()
                } else {
                    "The local control socket is currently implemented only on Linux.".to_owned()
                },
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
