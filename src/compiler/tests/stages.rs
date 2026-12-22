//! Run via tests/benchmark_stages.py. Keep this probe independent of the
//! candidate so the same source can be compiled against the baseline.
use super::*;
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "stage timings require an optimized build and an isolated runner"]
fn measure_stages() {
    let path = std::env::var("RUSK_STAGE_INPUT")
        .unwrap_or_else(|_| "tests/benchmarks/range_affine_range_sum.rusk".to_owned());
    let source = std::fs::read_to_string(&path).unwrap();
    let mut previous = Instant::now();
    let mut elapsed = || {
        let now = Instant::now();
        let ns = now.duration_since(previous).as_nanos();
        previous = now;
        ns
    };
    let compilation = load(&source, Path::new(&path)).unwrap();
    let load_ns = elapsed();
    let sources = &compilation.0.sources;
    let hir = hir::lower(&compilation.0.ast, sources).unwrap();
    let hir_ns = elapsed();
    for (index, function) in hir.functions.iter().enumerate() {
        function.validate_signature(index);
    }
    let check_hir_ns = elapsed();
    let mut lir = lir::lower(&hir, sources).unwrap();
    let lir_ns = elapsed();
    lir.validate_control_flow();
    let check_lir_ns = elapsed();
    lir.optimize();
    let optimize_ns = elapsed();
    lir.validate_control_flow();
    let recheck_lir_ns = elapsed();
    let ir = black_box(llvm::generate(&lir, sources, false).unwrap());
    let llvm_ns = elapsed();
    let cpp = black_box(cpp::generate(&lir, sources, false));
    let cpp_ns = elapsed();
    assert!(!ir.is_empty() && !cpp.is_empty());
    let sample = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "functions": hir.functions.len(),
        "load": load_ns, "hir": hir_ns, "check_hir": check_hir_ns,
        "lir": lir_ns, "check_lir": check_lir_ns, "optimize": optimize_ns,
        "recheck_lir": recheck_lir_ns, "llvm": llvm_ns, "cpp": cpp_ns,
    });
    println!("RUSK_STAGES {sample}");
}
