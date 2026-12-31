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
    Crumb,
    Cpp,
}

pub(crate) struct Compilation(source_loader::Loaded);

struct Lowered {
    lir: lir::Program,
    sources: crate::source::SourceFiles,
}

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

    fn lower(self) -> Result<Lowered, String> {
        let hir = self.checked_hir()?;
        // The IR owns its types and locations. Keep source metadata for
        // diagnostics and emission, but release each tree before the next pass.
        let sources = self.0.sources;
        drop(self.0.ast);
        let mut lir = lir::lower(&hir, &sources)?;
        drop(hir);
        lir.validate_control_flow();
        lir.optimize();
        lir.validate_control_flow();
        Ok(Lowered { lir, sources })
    }

    pub(crate) fn transpile(
        self,
        target: TranspileTarget,
        compact: bool,
    ) -> Result<String, String> {
        if matches!(target, TranspileTarget::Crumb) {
            if compact {
                return Err("--compact is unavailable for Crumb".into());
            }
            return crate::crumb::generate(&self.checked_hir()?, &self.0.sources);
        }
        self.lower()?.transpile(target, compact)
    }
}

impl Lowered {
    fn transpile(&self, target: TranspileTarget, compact: bool) -> Result<String, String> {
        Ok(match target {
            TranspileTarget::Crumb => unreachable!("Crumb is emitted directly from HIR"),
            TranspileTarget::LlvmIr => llvm::generate(&self.lir, &self.sources, compact)?,
            TranspileTarget::Cpp => cpp::generate(&self.lir, &self.sources, compact),
        })
    }
}

#[cfg(test)]
mod tests;
