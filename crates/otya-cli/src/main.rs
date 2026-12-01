use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use otya_core::cloudflare::{CloudflareApiToken, CloudflareTokenVerifier};
use otya_core::{DeploymentManifest, DeploymentPlan};

#[derive(Debug, Parser)]
#[command(
    name = "otya",
    version,
    about = "Otya Engine local control plane",
    subcommand_required = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate a versioned Otya deployment manifest.
    Manifest {
        #[command(subcommand)]
        command: ManifestCommand,
    },
    /// Build a desired-state preview. This command never changes infrastructure.
    Plan {
        /// Path to otya.toml.
        manifest: PathBuf,
    },
    /// Read-only Cloudflare account credential checks.
    Cloudflare {
        #[command(subcommand)]
        command: CloudflareCommand,
    },
    /// Report local engine build and supported control-plane capabilities.
    Doctor,
}

#[derive(Debug, Subcommand)]
enum ManifestCommand {
    /// Parse and validate a deployment manifest.
    Validate {
        /// Path to otya.toml.
        path: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum CloudflareCommand {
    /// Prompt for a token and verify that Cloudflare reports it as active.
    ///
    /// The token is not saved. This check does not validate account/resource scopes.
    VerifyToken,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Manifest { command } => match command {
            ManifestCommand::Validate { path } => {
                let manifest = load_manifest(&path)?;
                println!(
                    "Valid manifest: {} v{} ({} resources, {} secret references)",
                    manifest.application.id,
                    manifest.application.version,
                    manifest.resources.len(),
                    manifest.secrets.len()
                );
            }
        },
        Command::Plan { manifest: path } => {
            let manifest = load_manifest(&path)?;
            let plan = DeploymentPlan::from_manifest(&manifest);
            println!("{}", serde_json::to_string_pretty(&plan)?);
        }
        Command::Cloudflare { command } => match command {
            CloudflareCommand::VerifyToken => {
                let input = rpassword::prompt_password(
                    "Cloudflare API token (input hidden; it will not be saved): ",
                )
                .context("could not read token from terminal")?;
                let token = CloudflareApiToken::new(input)?;
                let verifier = CloudflareTokenVerifier::new()?;
                let verified = verifier.verify(&token)?;

                println!("Cloudflare token is active.");
                println!("Token identifier: {}", verified.id);
                if let Some(expires_on) = verified.expires_on {
                    println!("Expires on: {expires_on}");
                }
                println!(
                    "Note: token validity was verified; account and resource permissions have not yet been checked."
                );
            }
        },
        Command::Doctor => {
            println!("Otya Engine {}", env!("CARGO_PKG_VERSION"));
            println!("Host: {} / {}", std::env::consts::OS, std::env::consts::ARCH);
            println!("Manifest validation: available");
            println!("Desired-state planning: available (read-only)");
            println!("Cloudflare token verification: available (read-only)");
            println!("Cloudflare account inventory: not implemented");
            println!("Infrastructure apply/deploy: disabled in this build");
        }
    }

    Ok(())
}

fn load_manifest(path: &Path) -> Result<DeploymentManifest> {
    let contents = std::fs::read_to_string(path)
        .with_context(|| format!("could not read manifest at {}", path.display()))?;
    DeploymentManifest::parse(&contents)
        .with_context(|| format!("manifest validation failed for {}", path.display()))
}
