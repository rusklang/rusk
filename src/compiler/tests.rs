use super::*;
use crate::syntax;

mod borrowing;
mod calls;
mod collections;
mod control_flow;
mod crumb;
mod expressions;
mod generics;
mod io;
mod operator_traits;
mod operators;
mod optimization;
mod pipeline;
mod scope;
mod stages;
mod traits;
mod types;

fn transpile(source: &str, path: &Path) -> Result<String, String> {
    load(source, path)?.transpile(TranspileTarget::LlvmIr, false)
}
