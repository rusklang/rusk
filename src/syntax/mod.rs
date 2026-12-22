pub(crate) mod ast;
mod parser;

use crate::source::{SourceFiles, SourceId};
pub(crate) use parser::layout;

pub(crate) fn parse_file(
    source: &str,
    file: SourceId,
    sources: &SourceFiles,
) -> Result<ast::File, String> {
    parser::with_cst(source, sources.path(file), |tree| {
        ast::lower(tree, file, sources)
    })?
}

pub(crate) mod literal;
