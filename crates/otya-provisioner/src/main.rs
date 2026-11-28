use std::{error::Error, fs, path::PathBuf};

use clap::{Args, Parser, Subcommand};
use otya_provisioner::{build_plan, DeploymentManifest, Inventory};

#[derive(Debug, Parser)]
#[command(
    name = "otya",
    version,
    about = "Otya Engine deployment manifest and planning tools"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate a deployment manifest.
    Manifest {
        #[command(subcommand)]
        command: ManifestCommand,
    },
    /// Build a deployment plan without changing customer infrastructure.
    Deploy {
        #[command(subcommand)]
        command: DeployCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ManifestCommand {
    /// Parse and validate a .otya.toml deployment manifest.
    Check(PathArg),
}

#[derive(Debug, Args)]
struct PathArg {
    /// Manifest file path.
    path: PathBuf,
}

#[derive(Debug, Subcommand)]
enum DeployCommand {
    /// Compare desired resources with a saved inventory and print a JSON plan.
    Plan {
        /// Deployment manifest.
        #[arg(long)]
        manifest: PathBuf,
        /// Optional JSON inventory snapshot. An omitted inventory means no resources exist yet.
        #[arg(long)]
        inventory: Option<PathBuf>,
    },
}

fn main() {
    if let Err(error) = run() {
        eprintln!("otya: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let cli = Cli::parse();

    match cli.command {
        Command::Manifest { command } => match command {
            ManifestCommand::Check(args) => {
                let content = fs::read_to_string(&args.path)?;
                let manifest = DeploymentManifest::from_toml(&content)?;
                println!(
                    "Manifest valid: {} {} ({})",
                    manifest.application.name,
                    manifest.application.version,
                    manifest.application.id
                );
            }
        },
        Command::Deploy { command } => match command {
            DeployCommand::Plan {
                manifest,
                inventory,
            } => {
                let content = fs::read_to_string(&manifest)?;
                let manifest = DeploymentManifest::from_toml(&content)?;
                let inventory = match inventory {
                    Some(path) => {
                        let content = fs::read_to_string(path)?;
                        serde_json::from_str::<Inventory>(&content)?
                    }
                    None => Inventory::default(),
                };

                let plan = build_plan(&manifest, &inventory);
                println!("{}", serde_json::to_string_pretty(&plan)?);
                if !plan.safe_to_apply {
                    eprintln!("plan contains conflicts and must not be applied");
                } else if plan.approval_required {
                    eprintln!("production plan: explicit customer approval is required");
                }
            }
        },
    }

    Ok(())
}
