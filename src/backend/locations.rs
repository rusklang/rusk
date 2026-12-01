use crate::{
    frontend::ast::Span,
    ir::{
        hir::Call,
        lir::{Operation, Program},
    },
};
use std::{collections::BTreeMap, fmt::Write};

/// Build short location constructors for repeated paths.
#[derive(Default)]
pub(crate) struct Locations(BTreeMap<String, String>);

impl Locations {
    pub(crate) fn new(program: &Program, reachable: &[bool]) -> Self {
        let mut counts = BTreeMap::<&str, usize>::new();
        let bodies = std::iter::once(&program.main).chain(
            program
                .functions
                .iter()
                .filter(|f| reachable[f.id])
                .filter_map(|f| f.body.as_ref()),
        );
        for body in bodies {
            for op in body.blocks.iter().flat_map(|block| &block.instructions) {
                if let Operation::Call(call) = op
                    && !call.inherit_location
                {
                    *counts.entry(&call.span.file).or_default() += 1;
                }
            }
        }
        let mut names = BTreeMap::new();
        for (file, count) in counts {
            let name = format!("rusk_source_loc_{}", names.len());
            let literal = super::cpp::quoted(file);
            let full_size = literal.len() + "Loc{, , }".len();
            let helper_size = name.len() + "(,)".len();
            if count * full_size > count * helper_size + declaration(&name, &literal).len() {
                names.insert(file.to_owned(), name);
            }
        }
        Self(names)
    }

    pub(super) fn declarations(&self) -> String {
        self.0
            .iter()
            .map(|(file, name)| declaration(name, &super::cpp::quoted(file)))
            .collect()
    }

    pub(super) fn location(&self, span: &Span) -> String {
        if let Some(name) = self.0.get(&span.file) {
            return format!("{name}({},{})", span.line, span.column);
        }
        let mut output = String::from("Loc{");
        output.push_str(&super::cpp::quoted(&span.file));
        write!(output, ", {}, {}}}", span.line, span.column).unwrap();
        output
    }

    pub(super) fn call(&self, call: &Call) -> String {
        if call.inherit_location {
            "rusk_call_loc".into()
        } else {
            self.location(&call.span)
        }
    }
}

fn declaration(name: &str, literal: &str) -> String {
    format!("constexpr Loc {name}(unsigned l,unsigned c){{return {{{literal},l,c}};}}\n")
}
