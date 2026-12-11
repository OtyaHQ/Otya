#![forbid(unsafe_code)]

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process,
};

use otya_language::{Bytecode, compile_source, execute};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn resolve_source(input: &Path) -> Result<PathBuf, String> {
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
    Ok(input.to_path_buf())
}

fn output_path(source: &Path) -> PathBuf {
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
        .join(format!("{}.otbc", stem))
}

fn load_bytecode(path: &Path) -> Result<Bytecode, String> {
    let content = fs::read_to_string(path)
        .map_err(|error| format!("cannot read '{}': {}", path.display(), error))?;
    Bytecode::deserialize(&content)
}

fn create_project(name: &str) -> Result<(), String> {
    if name.is_empty()
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err("project name must contain only letters, numbers, '-' or '_'".to_string());
    }
    let root = PathBuf::from(name);
    if root.exists() {
        return Err(format!("path '{}' already exists", root.display()));
    }
    fs::create_dir_all(root.join("src"))
        .map_err(|error| format!("cannot create project: {}", error))?;
    let manifest = format!(
        "format = 1\n\n[package]\nname = \"{}\"\nversion = \"0.1.0\"\nlanguage = \"0.1\"\nsource = \"src/main.ot\"\n",
        name
    );
    fs::write(root.join("otya.toml"), manifest)
        .map_err(|error| format!("cannot write otya.toml: {}", error))?;
    fs::write(
        root.join("src").join("main.ot"),
        "module main;\n\nuse std::io;\n\nfn main() {\n    io::println(\"Hello from Otya!\");\n}\n",
    )
    .map_err(|error| format!("cannot write src/main.ot: {}", error))?;
    println!("Created Otya project '{}'.", name);
    println!("Next: cd {} && otya lang check", name);
    Ok(())
}

fn print_usage() {
    println!(
        "Otya {} — standalone compatibility alias\n\nPrefer the unified command: otya lang <new|check|build|run|doctor>\n\nUSAGE:\n  otya-lang new <name>\n  otya-lang check [file.ot|project-directory]\n  otya-lang build [file.ot|project-directory]\n  otya-lang run [file.ot|file.otbc|project-directory]\n  otya-lang doctor\n  otya-lang --version\n\nThe compiler supports fn main(), typed functions and returns, scoped variables, if/else, while,\ninteger arithmetic, booleans, text, comparisons, and io::println. Unsupported syntax is rejected.",
        VERSION
    );
}

fn run_cli() -> Result<(), String> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    if arguments.is_empty() || arguments[0] == "help" || arguments[0] == "--help" {
        print_usage();
        return Ok(());
    }
    if arguments[0] == "--version" || arguments[0] == "-V" {
        println!("otya-lang {}", VERSION);
        return Ok(());
    }
    match arguments[0].as_str() {
        "new" => {
            if arguments.len() != 2 {
                return Err("usage: otya-lang new <name>".to_string());
            }
            create_project(&arguments[1])
        }
        "doctor" => {
            if arguments.len() != 1 {
                return Err("usage: otya-lang doctor".to_string());
            }
            println!("Otya CLI: {}", VERSION);
            println!("Host: {}-{}", env::consts::OS, env::consts::ARCH);
            println!("Compiler: Rust bootstrap");
            println!("Runtime: Otya bytecode VM");
            println!("System engine integration: not installed in this prototype");
            Ok(())
        }
        "check" | "build" | "run" => {
            if arguments.len() > 2 {
                return Err(format!("too many arguments for '{}'", arguments[0]));
            }
            let input = PathBuf::from(arguments.get(1).map(String::as_str).unwrap_or("."));
            if arguments[0] == "run"
                && input.extension().and_then(|ext| ext.to_str()) == Some("otbc")
            {
                let bytecode = load_bytecode(&input)?;
                return execute(&bytecode, &mut io::stdout().lock());
            }
            let source_path = resolve_source(&input)?;
            let source = fs::read_to_string(&source_path)
                .map_err(|error| format!("cannot read '{}': {}", source_path.display(), error))?;
            let bytecode = compile_source(&source)
                .map_err(|error| format!("{}:{}: {}", source_path.display(), error.line, error))?;
            match arguments[0].as_str() {
                "check" => {
                    println!("Checked {} successfully.", source_path.display());
                    Ok(())
                }
                "build" => {
                    let destination = output_path(&source_path);
                    if let Some(parent) = destination.parent() {
                        fs::create_dir_all(parent)
                            .map_err(|error| format!("cannot create build directory: {}", error))?;
                    }
                    fs::write(&destination, bytecode.serialize())
                        .map_err(|error| format!("cannot write bytecode: {}", error))?;
                    println!(
                        "Built {} -> {}",
                        source_path.display(),
                        destination.display()
                    );
                    Ok(())
                }
                "run" => execute(&bytecode, &mut io::stdout().lock()),
                _ => unreachable!(),
            }
        }
        other => Err(format!(
            "unknown command '{}'; run 'otya-lang --help'",
            other
        )),
    }
}

fn main() {
    if let Err(error) = run_cli() {
        eprintln!("otya-lang: {}", error);
        process::exit(1);
    }
}
