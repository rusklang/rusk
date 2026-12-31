mod api;
mod cli;
mod codegen;
mod compiler;
mod crumb;
mod diagnostics;
mod format;
mod hir;
mod hooks;
mod lir;
mod metadata;
mod source;
mod syntax;
mod toolchain;
mod types;

use compiler::TranspileTarget;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use cli::CommandLine;

fn output_is_source(source: &Path, output: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (fs::metadata(source), fs::metadata(output)) {
            (Ok(source), Ok(output)) => {
                source.dev() == output.dev() && source.ino() == output.ino()
            }
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        match (source.canonicalize(), output.canonicalize()) {
            (Ok(source), Ok(output)) => source == output,
            _ => false,
        }
    }
}

fn read_source(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn generate(
    source: &Path,
    output: Option<&Path>,
    target: TranspileTarget,
    compact: bool,
) -> Result<String, String> {
    if let Some(path) = output
        && output_is_source(source, path)
    {
        return Err(format!(
            "output would overwrite source: {}",
            source.display()
        ));
    }
    let program = compiler::load(&read_source(source)?, source)?;
    if let Some(path) = output {
        for dependency in program.dependencies().iter().skip(1) {
            if output_is_source(dependency, path) {
                return Err(format!(
                    "output would overwrite source: {}",
                    dependency.display()
                ));
            }
        }
    }
    program.transpile(target, compact)
}

fn run(command: cli::Operation) -> Result<(), String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::SourceLoading);
    match command {
        cli::Operation::Doc(args) => api::doc(args),
        cli::Operation::Search(args) => api::search(args),
        cli::Operation::Fmt(args) => format::run(args),
        cli::Operation::Dependencies { file } => {
            let paths = compiler::dependencies(&read_source(&file)?, &file)?;
            let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Output);
            let mut stdout = io::stdout().lock();
            for path in paths {
                stdout
                    .write_all(path.as_os_str().as_encoded_bytes())
                    .and_then(|()| stdout.write_all(b"\n"))
                    .map_err(|e| format!("stdout: {e}"))?;
            }
            stdout.flush().map_err(|e| format!("stdout: {e}"))
        }
        cli::Operation::Compile {
            file,
            output,
            backend,
            optimization,
        } => {
            let default_output = if cfg!(windows) { "a.exe" } else { "a.out" };
            let output = output.unwrap_or_else(|| PathBuf::from(default_output));
            let llvm_ir = match backend {
                cli::Backend::Llvm => {
                    generate(&file, Some(&output), TranspileTarget::LlvmIr, false)?
                }
                cli::Backend::Crumb => {
                    let ir = generate(&file, Some(&output), TranspileTarget::Crumb, false)?;
                    toolchain::compile_crumb(&ir)?
                }
            };
            toolchain::link(&llvm_ir, &output, optimization)
        }
        cli::Operation::Transpile {
            file,
            output,
            target,
            compact,
        } => {
            let generated = generate(&file, output.as_deref(), target, compact)?;
            let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Output);
            match output {
                Some(path) => {
                    fs::write(&path, generated).map_err(|e| format!("{}: {e}", path.display()))
                }
                None => {
                    let mut stdout = io::stdout().lock();
                    stdout
                        .write_all(generated.as_bytes())
                        .and_then(|()| stdout.flush())
                        .map_err(|e| format!("stdout: {e}"))
                }
            }
        }
    }
}

fn main() -> ExitCode {
    diagnostics::install_panic_hook();
    let _stage = diagnostics::enter(diagnostics::Stage::Arguments);
    let result = match CommandLine::parse_args(env::args_os()) {
        Ok(cli) => run(cli.command).map(|()| ExitCode::SUCCESS),
        Err(error) => error
            .print()
            .map(|()| ExitCode::from(error.exit_code() as u8))
            .map_err(|e| format!("cannot write command-line diagnostic: {e}")),
    };
    match result {
        Ok(status) => status,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "{error}");
            ExitCode::FAILURE
        }
    }
}
