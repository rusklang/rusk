mod api;
mod cli;
mod codegen;
mod compiler;
mod diagnostics;
mod format;
mod hir;
mod legacy;
mod lir;
mod metadata;
mod source;
mod syntax;
mod types;

use compiler::TranspileTarget;
use std::{
    env,
    ffi::OsStr,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

use cli::{CommandLine, OptimizationLevel};

fn link(llvm_ir: &str, output: &Path, optimization: OptimizationLevel) -> Result<(), String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Linking);
    let clang = env::var_os("CLANG")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "clang".into());
    let mut child = Command::new(&clang)
        .arg(optimization.clang_flag())
        .args(["-Wno-override-module", "-x", "ir", "-", "-lm", "-o"])
        .arg(output)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start {clang:?}: {error}"))?;
    let write_result = child.stdin.take().unwrap().write_all(llvm_ir.as_bytes());
    let status = child
        .wait()
        .map_err(|error| format!("could not wait for {clang:?}: {error}"))?;
    if !status.success() {
        return Err(format!(
            "{clang:?} failed to build {}: {status}",
            output.display()
        ));
    }
    write_result.map_err(|error| format!("could not send LLVM IR to {clang:?}: {error}"))
}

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
            optimization,
        } => {
            let default_output = if cfg!(windows) { "a.exe" } else { "a.out" };
            let output = output.unwrap_or_else(|| PathBuf::from(default_output));
            let generated = generate(&file, Some(&output), TranspileTarget::LlvmIr, false)?;
            link(&generated, &output, optimization)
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
    let mut args = env::args_os().skip(1).peekable();
    let result = if args
        .peek()
        .is_some_and(|arg| arg == OsStr::new("--compat=0.1"))
    {
        args.next();
        let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Compatibility);
        legacy::run(args)
    } else {
        match CommandLine::parse_args(env::args_os()) {
            Ok(cli) => run(cli.command).map(|()| ExitCode::SUCCESS),
            Err(error) => error
                .print()
                .map(|()| ExitCode::from(error.exit_code() as u8))
                .map_err(|e| format!("cannot write command-line diagnostic: {e}")),
        }
    };
    match result {
        Ok(status) => status,
        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "{error}");
            ExitCode::FAILURE
        }
    }
}
