use super::*;

impl Lowering<'_, '_> {
    fn counted_range(end: Expression, reverse: bool) -> ForSource {
        let start = Expression::Number(Lexeme {
            text: "0".into(),
            position: end.position(),
        });
        ForSource::Range {
            start,
            end,
            step: None,
            reverse,
        }
    }

    fn indexed_rep(&self, bounds: &IndexedRep<'_>, reverse: bool) -> (Option<Lexeme>, ForSource) {
        let name = self.lexeme(&bounds.name.identifier);
        let first = self.lower_expression(&bounds.first);
        let source = match &bounds.indexed_rep_opt {
            None => Self::counted_range(first, reverse),
            Some(tail) => ForSource::Range {
                start: first,
                end: self.lower_expression(&tail.rep_end.end),
                step: tail
                    .rep_end
                    .rep_end_opt
                    .as_ref()
                    .map(|part| Box::new(self.lower_expression(&part.rep_step.expression))),
                reverse,
            },
        };
        (Some(name), source)
    }

    fn lower_test(
        &self,
        condition: &crate::syntax::parser::rusk_grammar_trait::Condition<'_>,
    ) -> ast::Condition {
        use crate::syntax::parser::rusk_grammar_trait::Condition;
        match condition {
            Condition::Expression(part) => {
                ast::Condition::Expression(self.lower_expression(&part.expression))
            }
            Condition::PatternCondition(part) => {
                let pattern = &part.pattern_condition;
                ast::Condition::Pattern {
                    pattern: self
                        .guarded_pattern(&pattern.let_pattern.pattern, &pattern.pattern_guard),
                    value: self.lower_expression(&pattern.expression),
                }
            }
        }
    }

    pub(super) fn guarded_pattern(
        &self,
        pattern: &CstPattern<'_>,
        guard: &PatternGuard<'_>,
    ) -> GuardedPattern {
        GuardedPattern {
            pattern: self.pattern(pattern),
            guard: guard
                .pattern_guard_opt
                .as_ref()
                .map(|part| Box::new(self.lower_expression(&part.expression))),
        }
    }

    pub(super) fn lower_loop(&self, label: Option<Lexeme>, form: &LoopForm<'_>) -> Statement {
        match form {
            LoopForm::DoStatement(statement) => {
                let statement = &statement.do_statement;
                Statement::While {
                    label,
                    test_after_body: true,
                    condition: ast::Condition::Expression(
                        self.lower_expression(&statement.condition),
                    ),
                    body: self.lower_block(&statement.body),
                    else_block: match statement.do_end.as_ref() {
                        DoEnd::LoopElse(end) => self.lower_block(&end.loop_else.block),
                        DoEnd::Semicolon(_) => Vec::new(),
                    },
                }
            }
            LoopForm::WhileStatement(statement) => {
                let statement = &statement.while_statement;
                Statement::While {
                    label,
                    test_after_body: false,
                    condition: self.lower_test(&statement.condition),
                    body: self.lower_block(&statement.body),
                    else_block: statement
                        .while_statement_opt
                        .as_ref()
                        .map_or_else(Vec::new, |branch| self.lower_block(&branch.loop_else.block)),
                }
            }
            LoopForm::LoopStatement(statement) => {
                let statement = &statement.loop_statement;
                Statement::While {
                    label,
                    test_after_body: false,
                    condition: ast::Condition::Expression(Expression::Bool {
                        value: true,
                        position: self.position(&statement.loop_keyword.loop_keyword),
                    }),
                    body: self.lower_block(&statement.block),
                    else_block: Vec::new(),
                }
            }
            LoopForm::RepStatement(statement) => {
                let statement = &statement.rep_statement;
                let (name, source) = match statement.rep_head.as_ref() {
                    RepHead::ForwardRep(part) => match part.forward_rep.rep_bounds.as_ref() {
                        RepBounds::IndexedRep(bounds) => {
                            self.indexed_rep(&bounds.indexed_rep, false)
                        }
                        RepBounds::Expression(count) => {
                            let end = self.lower_expression(&count.expression);
                            (None, Self::counted_range(end, false))
                        }
                    },
                    RepHead::ReverseRep(part) => {
                        self.indexed_rep(&part.reverse_rep.indexed_rep, true)
                    }
                };
                Statement::For {
                    label,
                    binding: ForBinding::Name(name),
                    source: Box::new(source),
                    body: self.lower_block(&statement.body),
                    else_block: statement
                        .rep_statement_opt
                        .as_ref()
                        .map_or_else(Vec::new, |part| self.lower_block(&part.loop_else.block)),
                }
            }
            LoopForm::ForStatement(statement) => {
                let statement = &statement.for_statement;
                let (binding, source) =
                    match statement.for_head.as_ref() {
                        ForHead::NamedFor(head) => {
                            let head = &head.named_for;
                            (
                                ForBinding::Name(Some(self.lexeme(&head.name.identifier))),
                                &head.for_source,
                            )
                        }
                        ForHead::TupleFor(head) => {
                            let head = &head.tuple_for;
                            (
                                ForBinding::Pattern(GuardedPattern {
                                    pattern: self.tuple_pattern(&head.pattern, &head.pattern_tail),
                                    guard: None,
                                }),
                                &head.for_source,
                            )
                        }
                        ForHead::PatternFor(head) => {
                            let head = &head.pattern_for;
                            (
                                ForBinding::Pattern(self.guarded_pattern(
                                    &head.let_pattern.pattern,
                                    &head.pattern_guard,
                                )),
                                &head.for_source,
                            )
                        }
                    };
                Statement::For {
                    label,
                    binding,
                    source: Box::new(self.lower_for_source(&source.first)),
                    body: self.lower_block(&statement.body),
                    else_block: statement
                        .for_statement_opt
                        .as_ref()
                        .map_or_else(Vec::new, |branch| self.lower_block(&branch.loop_else.block)),
                }
            }
        }
    }

    pub(super) fn lower_if_statement(&self, statement: &IfStatement<'_>) -> Statement {
        let else_block = statement
            .if_statement_opt
            .as_ref()
            .map_or_else(Vec::new, |branch| {
                match branch.else_clause.else_branch.as_ref() {
                    ElseBranch::Block(block) => self.lower_block(&block.block),
                    ElseBranch::IfStatement(statement) => {
                        vec![self.lower_if_statement(&statement.if_statement)]
                    }
                }
            });
        Statement::If {
            condition: self.lower_test(&statement.condition),
            then_block: self.lower_block(&statement.then_block),
            else_block,
        }
    }

    fn lower_for_source(&self, source: &CstExpression<'_>) -> ForSource {
        if let CstExpression::LogicalExpressionExpressionOpt(expr) = source
            && expr.expression_opt.is_none()
        {
            let expr = &expr.logical_expression;
            if let Some(tail) = &expr.logical_expression_opt
                && matches!(
                    tail.range_end.range_operator.as_ref(),
                    crate::syntax::parser::rusk_grammar_trait::RangeOperator::RangeDots(_)
                )
            {
                return ForSource::Range {
                    start: self.checked_expression(self.lower_or(&expr.first)),
                    end: self.checked_expression(self.lower_or(&tail.range_end.end)),
                    step: None,
                    reverse: false,
                };
            }
        }
        ForSource::Sequence(self.lower_expression(source))
    }

    pub(super) fn lower_if_expression(&self, expression: &IfExpression<'_>) -> Expression {
        let else_value = match expression.else_value.as_ref() {
            ElseValue::ValueBlock(block) => self.lower_value_block(&block.value_block),
            ElseValue::IfExpression(expression) => {
                self.lower_if_expression(&expression.if_expression)
            }
        };
        Expression::If {
            origin: IfOrigin::Written(self.position(&expression.keyword.if_keyword)),
            condition: Box::new(self.lower_test(&expression.condition)),
            then_value: Box::new(self.lower_value_block(&expression.then_value)),
            else_value: Box::new(else_value),
        }
    }
}
