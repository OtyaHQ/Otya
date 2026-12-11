#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use otya_syntax::parse;
use otya_semantics::check;

fn main() -> ExitCode {
    let arguments: Vec<String> = env::args().skip(1).collect();

    match arguments.as_slice() {
        [flag] if flag == "--help" || flag == "-h" => {
            print_help();
            ExitCode::SUCCESS
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("otya {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        [command, file] if command == "check" => check_file(file),
        _ => {
            print_help();
            ExitCode::from(2)
        }
    }
}

fn check_file(file_name: &str) -> ExitCode {
    let file_path = Path::new(file_name);

    if file_path
        .extension()
        .and_then(|extension| extension.to_str())
        != Some("ot")
    {
        eprintln!("error: Otya source files must use the .ot extension");
        return ExitCode::FAILURE;
    }

    let source = match fs::read_to_string(file_path) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("error: could not read {file_name}: {error}");
            return ExitCode::FAILURE;
        }
    };

    match parse(&source) {
        Ok(program) => {
            match check(&program) {
                Ok(()) => {
                    println!(
                        "{file_name}: check OK ({} function(s), {} import(s))",
                        program.functions.len(),
                        program.imports.len()
                    );
                    ExitCode::SUCCESS
                }
                Err(diagnostics) => {
                    for diagnostic in diagnostics {
                        let line_number = diagnostic.span.line.max(1);
                        let column_number = diagnostic.span.column.max(1);
                        let source_line = source.lines().nth(line_number - 1).unwrap_or("");
                        eprintln!("error: {}", diagnostic.message);
                        eprintln!(" --> {file_name}:{line_number}:{column_number}");
                        eprintln!("  |");
                        eprintln!("{line_number:>3} | {source_line}");
                        eprintln!("  | {}^", " ".repeat(column_number - 1));
                    }
                    ExitCode::FAILURE
                }
            }
        }
        Err(diagnostic) => {
            let line_number = diagnostic.span.line.max(1);
            let column_number = diagnostic.span.column.max(1);
            let source_line = source.lines().nth(line_number - 1).unwrap_or("");

            eprintln!("error: {}", diagnostic.message);
            eprintln!(" --> {file_name}:{line_number}:{column_number}");
            eprintln!("  |");
            eprintln!("{line_number:>3} | {source_line}");
            eprintln!("  | {}^", " ".repeat(column_number - 1));
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "Otya command-line tool\n\
         \n\
         Usage:\n\
           otya check <file.ot>   Parse and type-check the supported language subset\n\
           otya --version         Print the tool version\n\
           otya --help            Show this help\n\
         \n\
         The current bootstrap checks syntax only. Type checking, code generation,\n\
         WebAssembly output, and program execution are not available yet."
    );
}
