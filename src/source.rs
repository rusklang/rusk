use std::{
    fmt::Display,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct SourceId(usize);

#[derive(Default)]
pub(crate) struct SourceFiles {
    included_modules: Vec<SourceId>,
    files: Vec<(PathBuf, Option<String>)>,
}

impl SourceFiles {
    pub(crate) fn add(&mut self, path: PathBuf, text: Option<String>) -> SourceId {
        let id = SourceId(self.files.len());
        self.files.push((path, text));
        id
    }

    pub(crate) fn is_library(&self, id: SourceId) -> bool {
        self.files[id.0].1.is_none()
    }

    // An exact stdlib include still has user-visible source text and diagnostics.
    pub(crate) fn mark_included_module(&mut self, id: SourceId) {
        self.included_modules.push(id);
    }

    pub(crate) fn is_standard_definition(&self, id: SourceId) -> bool {
        self.is_library(id) || self.included_modules.contains(&id)
    }

    #[cfg(test)]
    pub(crate) fn library_paths(&self) -> impl Iterator<Item = &Path> {
        self.files
            .iter()
            .filter_map(|(path, source)| source.is_none().then_some(path.as_path()))
    }

    pub(crate) fn inputs(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.files
            .iter()
            .filter_map(|(p, s)| Some((p.as_path(), s.as_deref()?)))
    }

    pub(crate) fn path(&self, id: SourceId) -> &Path {
        &self.files[id.0].0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Position {
    pub(crate) file: SourceId,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

impl Position {
    pub(crate) fn diagnostic(self, sources: &SourceFiles, message: impl Display) -> String {
        format!(
            "{}:{}:{}: {message}",
            sources.path(self.file).display(),
            self.line,
            self.column
        )
    }
}
