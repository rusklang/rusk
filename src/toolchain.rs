use crate::cli::OptimizationLevel;
use std::{
    env,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

pub(crate) fn link(
    llvm_ir: &str,
    output: &Path,
    optimization: OptimizationLevel,
) -> Result<(), String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Linking);
    clang(llvm_ir, &[optimization.clang_flag()], Some(output)).map(|_| ())
}

pub(crate) fn optimize_ir(llvm_ir: &str) -> Result<String, String> {
    let bytes = clang(llvm_ir, &["-Oz", "-S", "-emit-llvm"], None)?;
    llvm_text(bytes, "Clang")
}

pub(crate) fn compile_crumb(ir: &str) -> Result<String, String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Llvm);
    let mut command = tool("CRUMB", "crumb");
    command.arg("-").stdout(Stdio::piped());
    let bytes = run(command, "CRUMB", ir, "Crumb", "convert Crumb to LLVM IR")?;
    llvm_text(bytes, "Crumb")
}

fn llvm_text(bytes: Vec<u8>, tool: &str) -> Result<String, String> {
    let ir = String::from_utf8(bytes).map_err(|e| format!("invalid LLVM IR from {tool}: {e}"))?;
    if ir.trim().is_empty() {
        return Err(format!("{tool} returned empty LLVM IR"));
    }
    Ok(ir)
}

fn tool(variable: &str, default: &str) -> Command {
    Command::new(
        env::var_os(variable)
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| default.into()),
    )
}

fn clang(llvm_ir: &str, flags: &[&str], executable: Option<&Path>) -> Result<Vec<u8>, String> {
    let mut command = tool("CLANG", "clang");
    command
        .args(flags)
        .args(["-Wno-override-module", "-x", "ir", "-"]);
    if let Some(path) = executable {
        command.args(["-lm", "-o"]).arg(path);
    } else {
        command.args(["-o", "-"]).stdout(Stdio::piped());
    }
    let action = match executable {
        Some(path) => format!("build {}", path.display()),
        None => "optimize LLVM IR".into(),
    };
    run(command, "CLANG", llvm_ir, "LLVM IR", &action)
}

fn run(
    mut command: Command,
    variable: &str,
    input: &str,
    language: &str,
    action: &str,
) -> Result<Vec<u8>, String> {
    let program = command.get_program().to_owned();
    let mut child = command.stdin(Stdio::piped()).spawn().map_err(|error| {
        format!("could not start {program:?}: {error} (check {variable} or PATH)")
    })?;
    // Both tools read the entire IR module before emitting output.
    let write_result = child.stdin.take().unwrap().write_all(input.as_bytes());
    let result = child
        .wait_with_output()
        .map_err(|error| format!("could not wait for {program:?}: {error}"))?;
    if !result.status.success() {
        return Err(format!("{program:?} failed to {action}: {}", result.status));
    }
    write_result.map_err(|error| format!("could not send {language} to {program:?}: {error}"))?;
    Ok(result.stdout)
}
