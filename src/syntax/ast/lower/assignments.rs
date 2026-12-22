use super::*;

impl Lowering<'_, '_> {
    pub(super) fn projection(&self, step: &PlaceStep<'_>) -> ast::Projection {
        match step {
            PlaceStep::Index(p) => ast::Projection::Index(
                self.position(&p.index.l_bracket),
                self.lower_expression(&p.index.expression),
            ),
            PlaceStep::Field(p) => {
                ast::Projection::Field(self.lexeme(&p.field.identifier.identifier))
            }
        }
    }

    // A single destructuring declaration snapshots the entire RHS. Its bindings
    // cannot collide with source identifiers. Evaluate each target only when
    // its assignment is reached, as for an ordinary field or subscript store.
    pub(super) fn assignment_pattern(
        &self,
        places: &crate::syntax::parser::rusk_grammar_trait::TuplePlaces<'_>,
        writes: &mut Vec<Statement>,
    ) -> ast::Pattern {
        use crate::syntax::parser::rusk_grammar_trait::AssignmentPlace;
        let fields = [
            places.assignment_place.as_ref(),
            places.assignment_place0.as_ref(),
        ]
        .into_iter()
        .chain(
            places
                .tuple_places_list
                .iter()
                .map(|p| p.assignment_place.as_ref()),
        )
        .map(|place| match place {
            AssignmentPlace::TuplePlaces(p) => self.assignment_pattern(&p.tuple_places, writes),
            AssignmentPlace::NamedPlace(p) => {
                let p = &p.named_place;
                let name = self.lexeme(&p.identifier.identifier);
                if name.text == "_" && p.named_place_list.is_empty() {
                    return ast::Pattern::Named(name, None);
                }
                let temporary = || Lexeme {
                    text: format!("$tuple{}", writes.len()),
                    position: name.position,
                };
                let binding = ast::Pattern::Named(temporary(), None);
                let value = Expression::Name(temporary());
                writes.push(Statement::Assign(ast::Assignment {
                    name,
                    indices: p
                        .named_place_list
                        .iter()
                        .map(|p| self.projection(&p.place_step))
                        .collect(),
                    compound: None,
                    value,
                }));
                binding
            }
        })
        .collect();
        ast::Pattern::Tuple(fields)
    }

    pub(super) fn compound(
        &self,
        operator: &AssignmentOperator<'_>,
    ) -> Option<(IntegerOp, Position)> {
        match operator {
            AssignmentOperator::Equ(_) => None,
            AssignmentOperator::RightShiftAssign(op) => Some((
                IntegerOp::ShiftRight,
                self.position(&op.right_shift_assign.joint_right.right_angle),
            )),
            AssignmentOperator::CompoundOperator(operator) => {
                let token = &operator.compound_operator.compound_operator;
                let op = match self.cst.text(token) {
                    "+=" => IntegerOp::Add,
                    "-=" => IntegerOp::Subtract,
                    "*=" => IntegerOp::Multiply,
                    "/=" => IntegerOp::Divide,
                    "%=" => IntegerOp::Remainder,
                    "&=" => IntegerOp::BitAnd,
                    "|=" => IntegerOp::BitOr,
                    "^=" => IntegerOp::BitXor,
                    "<<=" => IntegerOp::ShiftLeft,
                    "**=" => IntegerOp::Power,
                    "<?=" => IntegerOp::Minimum,
                    ">?=" => IntegerOp::Maximum,
                    _ => unreachable!("grammar only accepts known compound operators"),
                };
                Some((op, self.position(token)))
            }
        }
    }

    fn assign_place(
        mut target: Expression,
        compound: Option<(IntegerOp, Position)>,
        value: Expression,
    ) -> Result<ast::Assignment, Position> {
        let mut indices = Vec::new();
        loop {
            match target {
                Expression::Index {
                    position,
                    vector,
                    index,
                } => {
                    indices.push(ast::Projection::Index(position, *index));
                    target = *vector;
                }
                Expression::Field { receiver, name } => {
                    indices.push(ast::Projection::Field(name));
                    target = *receiver;
                }
                Expression::Name(name) => {
                    indices.reverse();
                    return Ok(ast::Assignment {
                        name,
                        indices,
                        compound,
                        value,
                    });
                }
                other => return Err(other.position()),
            }
        }
    }

    fn tuple_assignment_items(target: Expression) -> Result<(ast::Pattern, Expression), Position> {
        let position = target.position();
        if let Expression::Tuple { elements, .. } = target {
            let (bindings, results) = elements
                .into_iter()
                .map(Self::tuple_assignment_items)
                .collect::<Result<Vec<_>, _>>()?
                .into_iter()
                .unzip();
            return Ok((
                ast::Pattern::Tuple(bindings),
                Expression::Tuple {
                    position,
                    elements: results,
                },
            ));
        }
        let temporary = Lexeme {
            text: format!("$assigned{}_{}", position.line, position.column),
            position,
        };
        let value = Expression::Name(temporary.clone());
        let result = if matches!(&target, Expression::Name(name) if name.text == "_") {
            value
        } else {
            Expression::Assignment {
                position,
                target: Box::new(Self::assign_place(target, None, value)?),
            }
        };
        Ok((ast::Pattern::Named(temporary, None), result))
    }

    pub(super) fn assignment_expression(
        &self,
        expression: &CstExpression<'_>,
        allowed: bool,
    ) -> Expression {
        self.checked_expression(self.lower_assignment(expression, allowed))
    }

    fn lower_assignment(&self, expression: &CstExpression<'_>, allowed: bool) -> Expression {
        let (expression, assignment) = match expression {
            CstExpression::Lambda(part) => {
                let lambda = &part.lambda;
                return Expression::Lambda {
                    position: self.position(&lambda.l_paren),
                    parameters: ast::LambdaParameters::Typed(
                        lambda
                            .lambda_opt
                            .as_ref()
                            .map_or_else(Vec::new, |part| self.lower_bindings(&part.bindings)),
                    ),
                    body: Box::new(self.lower_expression(&lambda.expression)),
                };
            }
            CstExpression::LogicalExpressionExpressionOpt(part) => {
                (&part.logical_expression, &part.expression_opt)
            }
        };
        let value = self.lower_logical(expression);
        use crate::syntax::parser::rusk_grammar_trait::ExpressionTail;
        match assignment
            .as_ref()
            .map(|tail| tail.expression_tail.as_ref())
        {
            Some(ExpressionTail::AssignmentTail(part)) => {
                let tail = &part.assignment_tail;
                let compound = self.compound(&tail.assignment_operator);
                let position = match (compound, tail.assignment_operator.as_ref()) {
                    (Some((_, pos)), _) => pos,
                    (_, AssignmentOperator::Equ(token)) => self.position(&token.equ),
                    _ => unreachable!("compound operators carry their position"),
                };
                if !allowed {
                    self.syntax_error(
                        position,
                        "put parentheses around an assignment used as a value",
                    );
                }
                let rhs = self.assignment_expression(&tail.expression, true);
                let assignment = if compound.is_none() && matches!(value, Expression::Tuple { .. })
                {
                    Self::tuple_assignment_items(value).map(|(pattern, result)| Expression::Block {
                        position,
                        statements: vec![Statement::Let {
                            pattern,
                            ty: None,
                            failure: None,
                            value: rhs,
                        }],
                        tail: Box::new(result),
                    })
                } else {
                    Self::assign_place(value, compound, rhs).map(|target| Expression::Assignment {
                        position,
                        target: Box::new(target),
                    })
                };
                match assignment {
                    Ok(result) => result,
                    Err(pos) => {
                        self.syntax_error(pos, "invalid assignment target");
                        Expression::Unit(pos)
                    }
                }
            }
            Some(ExpressionTail::Coalescing(part)) => {
                let tail = &part.coalescing;
                Expression::Coalesce {
                    position: self.position(&tail.coalesce_operator.coalesce_operator),
                    option: Box::new(value),
                    fallback: Box::new(self.lower_expression(&tail.expression)),
                }
            }
            None => value,
        }
    }
}
