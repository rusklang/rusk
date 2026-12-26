//! Parol actions for CST construction, recursion limits and formatting hints.
use super::layout::Scanner;
use super::rusk_grammar_trait::*;
use parol_runtime::{ParolError, Token};
use std::path::Path;

pub(crate) const MAX_DEPTH: usize = 128;
const MAX_STATEMENTS: usize = 1024;

pub(super) fn location(source: &str, offset: usize) -> (usize, usize) {
    let before = &source[..offset];
    (
        before.bytes().filter(|&b| b == b'\n').count() + 1,
        before.rsplit('\n').next().unwrap().chars().count() + 1,
    )
}

// A full scanner pass is only necessary if the input might exceed the
// limit. All brackets before a quote or slash are literal delimiters
// (including '[' in '#['). Beyond that point count every opening bracket
// and ignore closers, since a string, character or comment could hide them.
fn may_exceed_depth(source: &str) -> bool {
    let mut depth = 0usize;
    let mut plain = true;
    for byte in source.bytes() {
        match byte {
            b'"' | b'\'' | b'/' => plain = false,
            b'(' | b'[' | b'{' => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return true;
                }
            }
            b')' | b']' | b'}' if plain => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    false
}

pub(super) fn delimiters(source: &str, path: &Path) -> Result<(), String> {
    if source.len() <= MAX_DEPTH || !may_exceed_depth(source) {
        return Ok(());
    }
    let mut depth = 0usize;
    for token in Scanner::new().tokens(source) {
        match token.text {
            "(" | "[" | "#[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            _ => continue,
        }
        if depth > MAX_DEPTH {
            let (line, column) = location(source, token.range.start);
            return Err(format!(
                "{}:{line}:{column}: delimiter nesting limit ({MAX_DEPTH}) exceeded",
                path.display()
            ));
        }
    }
    Ok(())
}

fn limit(token: &Token<'_>, name: &str, maximum: usize) -> ParolError {
    let line = token.location.start_line;
    let column = token.location.start_column;
    let message = format!("{line}:{column}: {name} limit ({maximum}) exceeded");
    ParolError::UserError(std::io::Error::other(message).into())
}

fn check_block(head: &BlockHead<'_>, statements: usize) -> parol_runtime::Result<()> {
    let (brace, extra) = match head {
        BlockHead::PlainBrace(b) => (&b.plain_brace.plain_brace, 0),
        BlockHead::LabelledBlockHead(b) => (&b.labelled_block_head.record_brace.plain_brace, 1),
    };
    if statements + extra > MAX_STATEMENTS {
        return Err(limit(brace, "block statement", MAX_STATEMENTS));
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct RuskGrammar<'source> {
    pub(super) visit: Option<&'source mut dyn FnMut(&Rusk<'_>)>,
    pub(super) layout: Option<super::layout::LayoutHints>,
    unary_depth: usize,
    expression_depth: usize,
    statement_branches: usize,
    expression_branches: usize,
}

// For a right-recursive production, its final child was the previous
// reduction of the same kind. A terminal production starts a new chain.
fn check_chain(depth: &mut usize, token: Option<&Token<'_>>) -> parol_runtime::Result<()> {
    let Some(token) = token else {
        *depth = 0;
        return Ok(());
    };
    *depth += 1;
    if *depth >= MAX_DEPTH {
        return Err(limit(token, "expression nesting", MAX_DEPTH));
    }
    Ok(())
}

// Record byte offsets only for the formatter, using the exact token selected
// by each production (not a guess from the surrounding text).
macro_rules! mark {
    ($action:ident, $node:ident, $set:ident, $($field:ident).+) => {
        fn $action(&mut self, node: &$node<'t>) -> parol_runtime::Result<()> {
            if let Some(layout) = &mut self.layout {
                layout.$set.insert(node.$($field).+.location.range().start);
            }
            Ok(())
        }
    };
}

impl<'t> RuskGrammarTrait<'t> for RuskGrammar<'t> {
    fn rusk(&mut self, root: &Rusk<'t>) -> parol_runtime::Result<()> {
        if let Some(visit) = self.visit.as_mut() {
            visit(root);
        }
        Ok(())
    }

    mark!(type_parameters, TypeParameters, angles, type_open);
    mark!(type_open, TypeOpen, angles, type_open);
    mark!(index, Index, indexes, l_bracket);
    mark!(
        function_declaration,
        FunctionDeclaration,
        declaration_ends,
        body.r_brace
    );
    mark!(
        struct_declaration,
        StructDeclaration,
        declaration_ends,
        r_brace
    );
    mark!(enum_declaration, EnumDeclaration, declaration_ends, r_brace);
    mark!(
        trait_declaration,
        TraitDeclaration,
        declaration_ends,
        r_brace
    );
    mark!(implementation, Implementation, declaration_ends, r_brace);
    mark!(
        derive_attribute,
        DeriveAttribute,
        declaration_ends,
        r_bracket
    );

    fn method_body(&mut self, node: &MethodBody<'t>) -> parol_runtime::Result<()> {
        if let (Some(layout), MethodBody::Block(body)) = (&mut self.layout, node) {
            layout
                .declaration_ends
                .insert(body.block.r_brace.location.range().start);
        }
        Ok(())
    }
    mark!(negative_pattern, NegativePattern, unary, minus);
    mark!(
        do_statement,
        DoStatement,
        do_while_conditions,
        while_keyword.while_keyword
    );
    mark!(
        shift_right,
        ShiftRight,
        joint_operators,
        right_angle.right_angle
    );
    mark!(greater_equal, GreaterEqual, joint_operators, equ);
    mark!(directive, Directive, directives, identifier.identifier);

    fn right_shift_assign(&mut self, node: &RightShiftAssign<'t>) -> parol_runtime::Result<()> {
        if let Some(layout) = &mut self.layout {
            layout
                .joint_operators
                .insert(node.joint_right0.right_angle.location.range().start);
            layout
                .joint_operators
                .insert(node.equ.location.range().start);
        }
        Ok(())
    }

    fn block_head(&mut self, node: &BlockHead<'t>) -> parol_runtime::Result<()> {
        if let Some(layout) = &mut self.layout {
            let brace = match node {
                BlockHead::PlainBrace(b) => &b.plain_brace.plain_brace,
                BlockHead::LabelledBlockHead(b) => &b.labelled_block_head.record_brace.plain_brace,
            };
            layout.blocks.insert(brace.location.range().start);
        }
        Ok(())
    }

    fn block(&mut self, block: &Block<'t>) -> parol_runtime::Result<()> {
        check_block(&block.block_head, block.block_list.len())
    }

    fn value_block(&mut self, block: &ValueBlock<'t>) -> parol_runtime::Result<()> {
        let mut items = block.value_items.as_ref();
        let mut count = 0;
        loop {
            count += items.value_items_list.len();
            let Some(rest) = items
                .value_items_opt
                .as_ref()
                .and_then(|v| v.value_items_opt0.as_ref())
            else {
                return check_block(&block.block_head, count);
            };
            count += 1;
            items = &rest.discarded_value.value_items;
        }
    }

    fn if_statement(&mut self, node: &IfStatement<'t>) -> parol_runtime::Result<()> {
        let chained = node.if_statement_opt.as_ref().is_some_and(|part| {
            matches!(
                part.else_clause.else_branch.as_ref(),
                ElseBranch::IfStatement(_)
            )
        });
        check_chain(
            &mut self.statement_branches,
            chained.then_some(&node.if_keyword.if_keyword),
        )
    }

    fn if_expression(&mut self, node: &IfExpression<'t>) -> parol_runtime::Result<()> {
        let chained = matches!(node.else_value.as_ref(), ElseValue::IfExpression(_));
        check_chain(
            &mut self.expression_branches,
            chained.then_some(&node.keyword.if_keyword),
        )
    }

    fn expression(&mut self, node: &Expression<'t>) -> parol_runtime::Result<()> {
        let token = match node {
            Expression::Lambda(n) => Some(&n.lambda.l_paren),
            Expression::LogicalExpressionExpressionOpt(n) => {
                n.expression_opt
                    .as_ref()
                    .map(|tail| match tail.expression_tail.as_ref() {
                        ExpressionTail::Coalescing(c) => {
                            &c.coalescing.coalesce_operator.coalesce_operator
                        }
                        ExpressionTail::AssignmentTail(a) => {
                            match a.assignment_tail.assignment_operator.as_ref() {
                                AssignmentOperator::Equ(e) => &e.equ,
                                AssignmentOperator::CompoundOperator(c) => {
                                    &c.compound_operator.compound_operator
                                }
                                AssignmentOperator::RightShiftAssign(r) => {
                                    &r.right_shift_assign.joint_right.right_angle
                                }
                            }
                        }
                    })
            }
        };
        check_chain(&mut self.expression_depth, token)
    }

    fn unary(&mut self, node: &Unary<'t>) -> parol_runtime::Result<()> {
        let token = match node {
            Unary::Negation(n) => &n.negation.minus,
            Unary::UnaryPlus(n) => &n.unary_plus.plus,
            Unary::BitNot(n) => &n.bit_not.tilde,
            Unary::LogicalNot(n) => &n.logical_not.bang,
            Unary::Power(n) => {
                return check_chain(
                    &mut self.unary_depth,
                    n.power
                        .power_opt
                        .as_ref()
                        .map(|tail| &tail.exponent.star_star),
                );
            }
        };
        if let Some(layout) = &mut self.layout {
            layout.unary.insert(token.location.range().start);
        }
        check_chain(&mut self.unary_depth, Some(token))
    }
}
