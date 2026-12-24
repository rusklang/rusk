mod derive;
#[cfg(all(test, feature = "profile-hir"))]
pub(crate) mod profile;
mod source_loader;
mod stdlib;

pub(crate) use source_loader::{dependencies, inspect_sources};
pub(crate) use stdlib::{documented_modules, parse_library_file};

use crate::{
    codegen::{cpp, llvm},
    hir, lir,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Default, clap::ValueEnum)]
pub(crate) enum TranspileTarget {
    #[default]
    LlvmIr,
    Cpp,
}

pub(crate) struct Compilation(source_loader::Loaded);

pub(crate) fn load(source: &str, path: &Path) -> Result<Compilation, String> {
    source_loader::load(source, path).map(Compilation)
}

impl Compilation {
    pub(crate) fn dependencies(&self) -> &[PathBuf] {
        &self.0.dependencies
    }

    fn checked_hir(&self) -> Result<hir::Program, String> {
        let hir = hir::lower(&self.0.ast, &self.0.sources)?;
        for (index, function) in hir.functions.iter().enumerate() {
            function.validate_signature(index);
        }
        Ok(hir)
    }

    fn optimized_lir(&self) -> Result<lir::Program, String> {
        let hir = self.checked_hir()?;
        let mut lir = lir::lower(&hir, &self.0.sources)?;
        lir.validate_control_flow();
        lir.optimize();
        lir.validate_control_flow();
        Ok(lir)
    }

    pub(crate) fn transpile(
        &self,
        target: TranspileTarget,
        compact: bool,
    ) -> Result<String, String> {
        let lir = self.optimized_lir()?;
        Ok(match target {
            TranspileTarget::LlvmIr => llvm::generate(&lir, &self.0.sources, compact)?,
            TranspileTarget::Cpp => cpp::generate(&lir, &self.0.sources, compact),
        })
    }
}

#[cfg(test)]
mod tests;
