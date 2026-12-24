//! The boundary between generated grammar nodes and the handwritten AST.
mod assignments;
mod control;
mod declarations;
mod expressions;
mod operators;
mod patterns;
mod statements;
mod traits;
mod types;

use super::{
    Call, ComparisonOp, Expression, File, ForBinding, ForSource, Function, GuardedPattern,
    IfOrigin, InputBinding, IntegerOp, Lexeme, Statement, TypeName, TypedBinding,
};
use crate::syntax::ast;
use crate::syntax::parser::MAX_DEPTH;
use crate::syntax::parser::rusk_grammar_trait::{CommonStatement, ValueBlock};
use crate::syntax::parser::{ToSpan, Token};
use crate::{
    source::{Position, SourceFiles, SourceId},
    syntax::parser::{
        Cst,
        rusk_grammar_trait::{
            Additive, Arguments, ArmValue, AssignmentOperator, Bindings, BitAnd, BitOr, BitXor,
            Block, BlockHead, CallArguments, CallBody, CallStart, Compared, Comparison, DoEnd,
            ElseBranch, ElseValue, Expression as CstExpression, Extremum, ExtremumOperator,
            ForHead, FunctionDeclaration, IfExpression, IfStatement, IndexedRep, InputTarget, Item,
            Literal, LogicalAnd, LoopForm, MethodCall, Multiplicative, NamedTail, NamedValue,
            OrExpression, Pattern as CstPattern, PatternAtom, PatternGuard, PlaceAction, PlaceStep,
            Postfix, PostfixPart, Primary, Product, RepBounds, RepHead, Shift, ShiftOperator,
            Statement as CstStatement, Sum, TypeArguments, TypeName as CstTypeName, TypeParameters,
            Unary, ValueBody, VectorLiteral, VectorTail,
        },
    },
};
use std::iter;

pub(crate) fn lower(cst: &Cst<'_>, file: SourceId, sources: &SourceFiles) -> Result<File, String> {
    let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::Ast);
    Lowering {
        cst,
        file,
        tuple_arities: Default::default(),
        expression_error: Default::default(),
    }
    .lower_file(sources)
}

struct Lowering<'tree, 'source> {
    cst: &'tree Cst<'source>,
    file: SourceId,
    expression_error: std::cell::RefCell<Option<(Position, String)>>,
    tuple_arities: std::cell::RefCell<std::collections::BTreeSet<usize>>,
}

impl Lowering<'_, '_> {
    fn lower_file(&self, sources: &SourceFiles) -> Result<File, String> {
        let cst = &self.cst.root;
        let interactive = self.interactive_directive(sources)?;
        let items = iter::once(cst.item.as_ref())
            .chain(cst.rusk_list.iter().map(|item| item.item.as_ref()))
            .map(|item| match item {
                Item::Statement(item) => match self.lower_statement(&item.statement) {
                    Statement::Function(function) => super::Item::Function(*function),
                    statement => super::Item::Statement(statement),
                },
                Item::TraitDeclaration(item) => {
                    super::Item::Contract(Box::new(self.trait_declaration(&item.trait_declaration)))
                }
                Item::Implementation(item) => {
                    super::Item::Contract(Box::new(self.implementation(&item.implementation)))
                }
                Item::DerivedType(item) => super::Item::Statement(Statement::TypeDeclaration(
                    self.derived_type(&item.derived_type),
                )),
                Item::Include(item) => {
                    super::Item::Include(self.lexeme(&item.include.string_literal.string_literal))
                }
            })
            .collect();
        if let Some((pos, message)) = self.expression_error.take() {
            return Err(pos.diagnostic(sources, message));
        }
        Ok(File {
            interactive,
            items,
            tuple_arities: self.tuple_arities.take(),
        })
    }

    fn interactive_directive(&self, sources: &SourceFiles) -> Result<Option<Position>, String> {
        let root = &self.cst.root;
        let directives = &root.directives.directives_list;
        let mut interactive = None;
        for (index, item) in directives.iter().enumerate() {
            let directive = &item.directive;
            let name = self.cst.text(directive.identifier.as_ref());
            let position = self.position(&directive.hash);
            if name != "interactive" {
                return Err(position.diagnostic(sources, format!("unknown directive '#{name}'")));
            }
            if self.cst.text(directive.as_ref()) != "#interactive" {
                return Err(position.diagnostic(sources, "write '#interactive' without spaces"));
            }
            if interactive.is_some() {
                return Err(position.diagnostic(sources, "duplicate '#interactive' directive"));
            }
            let next_start = directives
                .get(index + 1)
                .map_or_else(|| root.item.span().start, |next| next.span().start);
            if !self
                .cst
                .has_line_break_after(directive.as_ref(), next_start)
            {
                return Err(position.diagnostic(sources, "put '#interactive' on its own line"));
            }
            interactive = Some(position);
        }
        Ok(interactive)
    }

    fn syntax_error(&self, pos: Position, message: impl Into<String>) {
        self.expression_error
            .borrow_mut()
            .get_or_insert_with(|| (pos, message.into()));
    }

    // Refuse a single oversized fold before constructing a tree that would
    // overflow the stack even when dropping it after a diagnostic.
    fn chain<'a, T>(&self, position: Position, parts: &'a [T]) -> &'a [T] {
        if parts.len() >= MAX_DEPTH {
            self.syntax_error(
                position,
                format!("expression nesting limit ({MAX_DEPTH}) exceeded"),
            );
            &[]
        } else {
            parts
        }
    }

    fn checked_expression(&self, value: Expression) -> Expression {
        if value.exceeds_depth(0) {
            let position = value.position();
            self.syntax_error(
                position,
                format!("expression nesting limit ({MAX_DEPTH}) exceeded"),
            );
            Expression::Unit(position)
        } else {
            value
        }
    }

    fn lexeme(&self, token: &Token<'_>) -> Lexeme {
        Lexeme {
            text: self.cst.text(token).to_owned(),
            position: self.position(token),
        }
    }

    fn position(&self, token: &Token<'_>) -> Position {
        Position {
            file: self.file,
            line: token.location.start_line,
            column: token.location.start_column,
        }
    }
}
