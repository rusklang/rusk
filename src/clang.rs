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
    run(llvm_ir, &[optimization.clang_flag()], Some(output)).map(|_| ())
}

pub(crate) fn optimize_ir(llvm_ir: &str) -> Result<String, String> {
    let bytes = run(llvm_ir, &["-Oz", "-S", "-emit-llvm"], None)?;
    let ir = String::from_utf8(bytes).map_err(|e| format!("invalid LLVM IR from Clang: {e}"))?;
    if ir.trim().is_empty() {
        return Err("Clang returned empty LLVM IR".into());
    }
    Ok(ir)
}

fn run(llvm_ir: &str, flags: &[&str], executable: Option<&Path>) -> Result<Vec<u8>, String> {
    let clang = env::var_os("CLANG")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "clang".into());
    let mut command = Command::new(&clang);
    command
        .args(flags)
        .args(["-Wno-override-module", "-x", "ir", "-"]);
    if let Some(path) = executable {
        command.args(["-lm", "-o"]).arg(path);
    } else {
        command.args(["-o", "-"]).stdout(Stdio::piped());
    }
    let mut child = command
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|error| format!("could not start {clang:?}: {error}"))?;
    // Clang reads the entire IR module before emitting output.
    let write_result = child.stdin.take().unwrap().write_all(llvm_ir.as_bytes());
    let result = child
        .wait_with_output()
        .map_err(|error| format!("could not wait for {clang:?}: {error}"))?;
    if !result.status.success() {
        let action = match executable {
            Some(path) => format!("build {}", path.display()),
            None => "optimize LLVM IR".into(),
        };
        return Err(format!("{clang:?} failed to {action}: {}", result.status));
    }
    write_result.map_err(|error| format!("could not send LLVM IR to {clang:?}: {error}"))?;
    Ok(result.stdout)
}
