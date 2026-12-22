use super::*;

impl Lowering<'_, '_> {
    pub(super) fn lower_logical(
        &self,
        expression: &crate::syntax::parser::rusk_grammar_trait::LogicalExpression<'_>,
    ) -> Expression {
        let left = self.lower_or(&expression.first);
        let Some(tail) = &expression.logical_expression_opt else {
            return left;
        };
        self.range_end(Some(left), &tail.range_end)
    }

    pub(super) fn range_end(
        &self,
        left: Option<Expression>,
        end: &crate::syntax::parser::rusk_grammar_trait::RangeEnd<'_>,
    ) -> Expression {
        use crate::syntax::parser::rusk_grammar_trait::RangeOperator;
        let (position, name) = match end.range_operator.as_ref() {
            RangeOperator::RangeDots(op) => (self.position(&op.range_dots.range_dots), "__range__"),
            RangeOperator::InclusiveDots(op) => (
                self.position(&op.inclusive_dots.inclusive_dots),
                "__range_inclusive__",
            ),
        };
        Self::range(position, name, left, Some(self.lower_or(&end.end)))
    }

    pub(super) fn range(
        position: Position,
        name: &str,
        left: Option<Expression>,
        right: Option<Expression>,
    ) -> Expression {
        let left = left.unwrap_or_else(|| {
            Expression::Number(Lexeme {
                text: "0".into(),
                position,
            })
        });
        Expression::Call(Call {
            callee: None,
            keywords: Vec::new(),
            name: Lexeme {
                text: name.into(),
                position,
            },
            method: false,
            type_arguments: Vec::new(),
            arguments: iter::once(left).chain(right).collect(),
        })
    }

    pub(super) fn lower_or(&self, expression: &OrExpression<'_>) -> Expression {
        let mut left = self.lower_and(&expression.logical_and);
        for tail in self.chain(left.position(), &expression.or_expression_list) {
            let tail = &tail.disjunction;
            let position = self.position(&tail.or_or);
            left = logical_if(
                position,
                left,
                Expression::Bool {
                    value: true,
                    position,
                },
                self.lower_and(&tail.logical_and),
            );
        }
        left
    }

    fn lower_and(&self, expression: &LogicalAnd<'_>) -> Expression {
        let mut left = self.lower_bit_or(&expression.bit_or);
        for tail in self.chain(left.position(), &expression.logical_and_list) {
            let tail = &tail.conjunction;
            let position = self.position(&tail.amp_amp);
            left = logical_if(
                position,
                left,
                self.lower_bit_or(&tail.bit_or),
                Expression::Bool {
                    value: false,
                    position,
                },
            );
        }
        left
    }

    fn lower_bit_or(&self, expression: &BitOr<'_>) -> Expression {
        let mut left = self.lower_bit_xor(&expression.bit_xor);
        for tail in self.chain(left.position(), &expression.bit_or_list) {
            let tail = &tail.bit_or_tail;
            left = self.binary(
                IntegerOp::BitOr,
                &tail.or,
                left,
                self.lower_bit_xor(&tail.bit_xor),
            );
        }
        left
    }

    fn lower_bit_xor(&self, expression: &BitXor<'_>) -> Expression {
        let mut left = self.lower_bit_and(&expression.bit_and);
        for tail in self.chain(left.position(), &expression.bit_xor_list) {
            let tail = &tail.bit_xor_tail;
            left = self.binary(
                IntegerOp::BitXor,
                &tail.circumflex,
                left,
                self.lower_bit_and(&tail.bit_and),
            );
        }
        left
    }

    fn lower_bit_and(&self, expression: &BitAnd<'_>) -> Expression {
        let mut left = self.lower_compared(&expression.compared);
        for tail in self.chain(left.position(), &expression.bit_and_list) {
            let tail = &tail.bit_and_tail;
            left = self.binary(
                IntegerOp::BitAnd,
                &tail.amp,
                left,
                self.lower_compared(&tail.compared),
            );
        }
        left
    }

    fn lower_compared(&self, expression: &Compared<'_>) -> Expression {
        let left = self.lower_three_way(&expression.three_way);
        let mut comparisons = expression
            .compared_list
            .iter()
            .map(|tail| self.lower_comparison(&tail.comparison));
        let Some(first) = comparisons.next() else {
            return left;
        };
        Expression::Compare {
            left: Box::new(left),
            first: Box::new(first),
            rest: comparisons.collect(),
        }
    }

    fn lower_comparison(&self, tail: &Comparison<'_>) -> ast::Comparison {
        let (op, operator, right) = match tail {
            Comparison::Equal(tail) => (
                ComparisonOp::Equal,
                &tail.equal.equ_equ,
                &tail.equal.three_way,
            ),
            Comparison::NotEqual(tail) => (
                ComparisonOp::NotEqual,
                &tail.not_equal.bang_equ,
                &tail.not_equal.three_way,
            ),
            Comparison::Less(tail) => (
                ComparisonOp::Less,
                &tail.less.type_open,
                &tail.less.three_way,
            ),
            Comparison::LessEqual(tail) => (
                ComparisonOp::LessEqual,
                &tail.less_equal.l_t_equ,
                &tail.less_equal.three_way,
            ),
            Comparison::Greater(tail) => (
                ComparisonOp::Greater,
                &tail.greater.right_angle.right_angle,
                &tail.greater.three_way,
            ),
            Comparison::GreaterEqual(tail) => (
                ComparisonOp::GreaterEqual,
                &tail.greater_equal.joint_right.right_angle,
                &tail.greater_equal.three_way,
            ),
        };
        ast::Comparison {
            op,
            operator: if matches!(op, ComparisonOp::GreaterEqual) {
                ast::Lexeme {
                    text: ">=".into(),
                    position: self.position(operator),
                }
            } else {
                self.lexeme(operator)
            },
            right: self.lower_three_way(right),
        }
    }

    fn lower_three_way(
        &self,
        expression: &crate::syntax::parser::rusk_grammar_trait::ThreeWay<'_>,
    ) -> Expression {
        let left = self.lower_extremum(&expression.extremum);
        let Some(tail) = &expression.three_way_opt else {
            return left;
        };
        let tail = &tail.three_way_tail;
        Expression::ThreeWay(Call {
            callee: None,
            keywords: Vec::new(),
            method: false,
            name: Lexeme {
                text: "<=>".into(),
                position: self.position(&tail.spaceship.spaceship),
            },
            type_arguments: Vec::new(),
            arguments: vec![left, self.lower_extremum(&tail.extremum)],
        })
    }

    fn lower_extremum(&self, expression: &Extremum<'_>) -> Expression {
        let mut left = self.lower_shift(&expression.shift);
        for tail in self.chain(left.position(), &expression.extremum_list) {
            let (op, operator, right) = match tail.extremum_operator.as_ref() {
                ExtremumOperator::Minimum(tail) => (
                    IntegerOp::Minimum,
                    &tail.minimum.l_t_quest,
                    &tail.minimum.shift,
                ),
                ExtremumOperator::Maximum(tail) => (
                    IntegerOp::Maximum,
                    &tail.maximum.g_t_quest,
                    &tail.maximum.shift,
                ),
            };
            left = self.binary(op, operator, left, self.lower_shift(right));
        }
        left
    }

    fn lower_shift(&self, expression: &Shift<'_>) -> Expression {
        let mut left = self.lower_sum(&expression.sum);
        for tail in self.chain(left.position(), &expression.shift_list) {
            let (op, operator, right) = match tail.shift_operator.as_ref() {
                ShiftOperator::ShiftLeft(tail) => (
                    IntegerOp::ShiftLeft,
                    &tail.shift_left.l_t_l_t,
                    &tail.shift_left.sum,
                ),
                ShiftOperator::ShiftRight(tail) => (
                    IntegerOp::ShiftRight,
                    &tail.shift_right.joint_right.right_angle,
                    &tail.shift_right.sum,
                ),
            };
            left = self.binary(op, operator, left, self.lower_sum(right));
        }
        left
    }

    fn lower_sum(&self, sum: &Sum<'_>) -> Expression {
        let mut left = self.lower_product(&sum.product);
        for tail in self.chain(left.position(), &sum.sum_list) {
            let (op, operator, right) = match tail.additive.as_ref() {
                Additive::Add(tail) => (IntegerOp::Add, &tail.add.plus, &tail.add.product),
                Additive::Subtract(tail) => (
                    IntegerOp::Subtract,
                    &tail.subtract.minus,
                    &tail.subtract.product,
                ),
            };
            left = self.binary(op, operator, left, self.lower_product(right));
        }
        left
    }

    fn lower_product(&self, product: &Product<'_>) -> Expression {
        let mut left = self.lower_unary(&product.unary);
        for tail in self.chain(left.position(), &product.product_list) {
            let (op, operator, right) = match tail.multiplicative.as_ref() {
                Multiplicative::Multiply(tail) => (
                    IntegerOp::Multiply,
                    &tail.multiply.star,
                    &tail.multiply.unary,
                ),
                Multiplicative::Divide(tail) => {
                    (IntegerOp::Divide, &tail.divide.slash, &tail.divide.unary)
                }
                Multiplicative::Remainder(tail) => (
                    IntegerOp::Remainder,
                    &tail.remainder.percent,
                    &tail.remainder.unary,
                ),
            };
            left = self.binary(op, operator, left, self.lower_unary(right));
        }
        left
    }

    fn binary(
        &self,
        op: IntegerOp,
        operator: &Token<'_>,
        left: Expression,
        right: Expression,
    ) -> Expression {
        Expression::Binary {
            op,
            operator: if matches!(op, IntegerOp::ShiftRight) {
                ast::Lexeme {
                    text: ">>".into(),
                    position: self.position(operator),
                }
            } else {
                self.lexeme(operator)
            },
            left: Box::new(left),
            right: Box::new(right),
        }
    }

    fn lower_unary(&self, expression: &Unary<'_>) -> Expression {
        match expression {
            Unary::UnaryPlus(expression) => {
                let expression = &expression.unary_plus;
                Expression::Positive {
                    operator: self.lexeme(&expression.plus),
                    operand: Box::new(self.lower_unary(&expression.unary)),
                }
            }
            Unary::BitNot(expression) => {
                let expression = &expression.bit_not;
                Expression::BitNot {
                    operator: self.lexeme(&expression.tilde),
                    operand: Box::new(self.lower_unary(&expression.unary)),
                }
            }
            Unary::Negation(expression) => Expression::Negate {
                operator: self.lexeme(&expression.negation.minus),
                operand: Box::new(self.lower_unary(&expression.negation.unary)),
            },
            Unary::LogicalNot(expression) => {
                let expression = &expression.logical_not;
                Expression::LogicalNot {
                    operator: self.lexeme(&expression.bang),
                    operand: Box::new(self.lower_unary(&expression.unary)),
                }
            }
            Unary::Power(expression) => {
                let expression = &expression.power;
                let base = self.lower_postfix(&expression.postfix);
                let Some(exponent) = &expression.power_opt else {
                    return base;
                };
                let exponent = &exponent.exponent;
                self.binary(
                    IntegerOp::Power,
                    &exponent.star_star,
                    base,
                    self.lower_unary(&exponent.unary),
                )
            }
        }
    }
}

fn logical_if(
    position: Position,
    condition: Expression,
    then_value: Expression,
    else_value: Expression,
) -> Expression {
    Expression::If {
        origin: IfOrigin::Logical(position),
        condition: Box::new(ast::Condition::Expression(condition)),
        then_value: Box::new(then_value),
        else_value: Box::new(else_value),
    }
}
