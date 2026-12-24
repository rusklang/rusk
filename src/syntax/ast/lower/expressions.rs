use super::*;
use crate::hooks;

impl Lowering<'_, '_> {
    pub(super) fn lower_expression(&self, expression: &CstExpression<'_>) -> Expression {
        self.assignment_expression(expression, false)
    }

    pub(super) fn lower_index(
        &self,
        index: &crate::syntax::parser::rusk_grammar_trait::IndexBody<'_>,
    ) -> Expression {
        use crate::syntax::parser::rusk_grammar_trait::{IndexBody, PrefixRange};
        match index {
            IndexBody::ExpressionIndexBodyOpt(part) => {
                let value = self.lower_expression(&part.expression);
                if let Some(end) = &part.index_body_opt {
                    Self::range(
                        self.position(&end.slice_end.range_dots),
                        "__range_from__",
                        Some(value),
                        None,
                    )
                } else {
                    value
                }
            }
            IndexBody::PrefixRange(part) => match part.prefix_range.as_ref() {
                PrefixRange::RangeEnd(expr) => self.range_end(None, &expr.range_end),
                PrefixRange::SliceEnd(expr) => Self::range(
                    self.position(&expr.slice_end.range_dots),
                    "__range_from__",
                    None,
                    None,
                ),
            },
        }
    }

    pub(super) fn lower_postfix(&self, postfix: &Postfix<'_>) -> Expression {
        let mut value = self.lower_primary(&postfix.primary);
        for (index, tail) in self
            .chain(value.position(), &postfix.postfix_list)
            .iter()
            .enumerate()
        {
            let direct = index == 0 && matches!(postfix.primary.as_ref(), Primary::NamedValue(_));
            value = self.postfix_part(value, &tail.postfix_part, direct);
        }
        value
    }

    pub(super) fn application(
        &self,
        value: Expression,
        body: &CallBody<'_>,
        direct: bool,
    ) -> Expression {
        let (arguments, keywords) = self.call_body(body);
        match value {
            Expression::Variant { owner, variant, .. } if direct => Expression::Variant {
                owner,
                variant,
                invocation: Some(keywords.into_boxed_slice()),
                payload: arguments,
            },
            other => {
                let (callee, name, type_arguments) = match other {
                    Expression::Name(name) if direct => (None, name, Vec::new()),
                    Expression::SpecializedFunction(name, types) if direct => (None, name, types),
                    receiver => (
                        Some(Box::new(receiver)),
                        Lexeme {
                            text: "expression".into(),
                            position: self.position(&body.l_paren),
                        },
                        Vec::new(),
                    ),
                };
                Expression::Call(Call {
                    callee,
                    name,
                    type_arguments,
                    arguments,
                    keywords,
                    method: false,
                })
            }
        }
    }

    pub(super) fn postfix_part(
        &self,
        value: Expression,
        part: &PostfixPart<'_>,
        direct: bool,
    ) -> Expression {
        match part {
            PostfixPart::CallBody(part) => self.application(value, &part.call_body, direct),
            PostfixPart::Field(part) => Expression::Field {
                receiver: Box::new(value),
                name: self.lexeme(&part.field.identifier.identifier),
            },
            PostfixPart::Unwrap(part) => Expression::Call(ast::Call {
                callee: None,
                keywords: Vec::new(),
                method: false,
                name: Lexeme {
                    text: hooks::UNWRAP.into(),
                    position: self.position(&part.unwrap.unwrap),
                },
                type_arguments: Vec::new(),
                arguments: vec![value],
            }),
            PostfixPart::Index(tail) => Expression::Index {
                position: self.position(&tail.index.l_bracket),
                vector: Box::new(value),
                index: Box::new(self.lower_index(&tail.index.index_body)),
            },
            PostfixPart::MethodCall(tail) => {
                Expression::Call(self.lower_method_call(value, &tail.method_call))
            }
        }
    }
    pub(super) fn lower_literal(&self, literal: &Literal<'_>) -> Expression {
        match literal {
            Literal::NumberLiteral(literal) => {
                Expression::Number(self.lexeme(&literal.number_literal.number_literal))
            }
            Literal::CharLiteral(literal) => {
                Expression::Char(self.lexeme(&literal.char_literal.char_literal))
            }
            Literal::StringLiteral(literal) => {
                Expression::Str(self.lexeme(&literal.string_literal.string_literal))
            }
            Literal::TrueLiteral(literal) => Expression::Bool {
                value: true,
                position: self.position(&literal.true_literal.true_literal),
            },
            Literal::FalseLiteral(literal) => Expression::Bool {
                value: false,
                position: self.position(&literal.false_literal.false_literal),
            },
        }
    }

    fn lower_primary(&self, primary: &Primary<'_>) -> Expression {
        match primary {
            Primary::ValueBlock(part) => self.lower_value_block(&part.value_block),
            Primary::MatchExpression(node) => {
                let m = &node.match_expression;
                Expression::Match(ast::Match {
                    position: self.position(&m.match_keyword.match_keyword),
                    subject: Box::new(self.lower_expression(&m.expression)),
                    arms: m
                        .match_expression_list
                        .iter()
                        .map(|part| {
                            let arm = &part.value_arm;
                            let body = match arm.arm_value.as_ref() {
                                ArmValue::BlockArrowValueBlockArmValueOpt(block) => {
                                    self.lower_value_block(&block.value_block)
                                }
                                ArmValue::ExprArrowExpressionListComma(expr) => {
                                    self.lower_expression(&expr.expression)
                                }
                            };
                            (
                                self.guarded_pattern(
                                    &arm.arm_head.pattern,
                                    &arm.arm_head.pattern_guard,
                                ),
                                body,
                            )
                        })
                        .collect(),
                })
            }
            Primary::VectorLiteral(literal) => self.lower_vector(&literal.vector_literal),
            Primary::Literal(part) => self.lower_literal(&part.literal),
            Primary::NamedValue(value) => self.lower_named_value(&value.named_value),
            Primary::IfExpression(expression) => {
                self.lower_if_expression(&expression.if_expression)
            }
            Primary::Parenthesized(expression) => {
                let group = &expression.parenthesized;
                let first = self
                    .assignment_expression(&group.expression, group.parenthesized_opt.is_none());
                if let Some(tail) = &group.parenthesized_opt {
                    let mut elements = vec![first];
                    elements.extend(self.lower_arguments(&tail.arguments));
                    self.tuple_arities.borrow_mut().insert(elements.len());
                    Expression::Tuple {
                        position: self.position(&group.l_paren),
                        elements,
                    }
                } else {
                    first
                }
            }
        }
    }

    fn lower_vector(&self, literal: &VectorLiteral<'_>) -> Expression {
        let position = self.position(&literal.l_bracket);
        let Some(elements) = &literal.vector_literal_opt else {
            return Expression::Vector {
                position,
                elements: Vec::new(),
            };
        };
        let elements = &elements.vector_elements;
        let first = self.lower_expression(&elements.expression);
        match elements
            .vector_elements_opt
            .as_ref()
            .map(|tail| tail.vector_tail.as_ref())
        {
            Some(VectorTail::RepeatElements(tail)) => Expression::RepeatVector {
                position,
                value: Box::new(first),
                length: Box::new(self.lower_expression(&tail.repeat_elements.expression)),
            },
            tail => {
                let mut elements = vec![first];
                if let Some(VectorTail::MoreElements(tail)) = tail {
                    let more = &tail.more_elements;
                    elements.push(self.lower_expression(&more.expression));
                    elements.extend(
                        more.more_elements_list
                            .iter()
                            .map(|item| self.lower_expression(&item.expression)),
                    );
                }
                Expression::Vector { position, elements }
            }
        }
    }

    fn lower_named_value(&self, value: &NamedValue<'_>) -> Expression {
        let name = self.lexeme(&value.identifier.identifier);
        let Some(tail) = &value.named_value_opt else {
            return Expression::Name(name);
        };
        let (types, body) = match tail.named_tail.as_ref() {
            NamedTail::TypeArgumentsNamedTailOpt(part) => {
                let Some(tail) = &part.named_tail_opt else {
                    return Expression::SpecializedFunction(
                        name,
                        self.type_arguments(&part.type_arguments),
                    );
                };
                (Some(part.type_arguments.as_ref()), &tail.value_body)
            }
            NamedTail::ValueBody(part) => (None, &part.value_body),
        };
        let type_arguments = types.map_or_else(Vec::new, |t| self.type_arguments(t));
        match body.as_ref() {
            ValueBody::VariantConstructor(part) => {
                let p = &part.variant_constructor;
                Expression::Variant {
                    owner: TypeName {
                        name,
                        arguments: type_arguments,
                    },
                    variant: self.lexeme(&p.variant.identifier),
                    invocation: None,
                    payload: Vec::new(),
                }
            }
            ValueBody::RecordValue(item) => {
                let record = &item.record_value;
                Expression::Record {
                    name,
                    type_arguments,
                    fields: iter::once(record.record_entry.as_ref())
                        .chain(
                            record
                                .record_value_list
                                .iter()
                                .map(|p| p.record_entry.as_ref()),
                        )
                        .map(|field| {
                            (
                                self.lexeme(&field.identifier.identifier),
                                self.lower_expression(&field.expression),
                            )
                        })
                        .collect(),
                }
            }
        }
    }

    pub(super) fn lower_method_call(&self, receiver: Expression, method: &MethodCall<'_>) -> Call {
        let (mut arguments, keywords) = self.call_body(&method.call_arguments.call_body);
        arguments.insert(0, receiver);
        Call {
            callee: None,
            keywords,
            method: true,
            name: self.lexeme(&method.identifier.identifier),
            type_arguments: self.lower_type_arguments(&method.call_arguments),
            arguments,
        }
    }

    fn call_body(&self, body: &CallBody<'_>) -> (Vec<Expression>, Vec<Lexeme>) {
        body.call_body_opt
            .as_ref()
            .map_or_else(Default::default, |part| self.call_items(&part.call_items))
    }

    pub(super) fn call_items(
        &self,
        items: &crate::syntax::parser::rusk_grammar_trait::CallItems<'_>,
    ) -> (Vec<Expression>, Vec<Lexeme>) {
        let mut keywords: Vec<Lexeme> = Vec::new();
        let mut arguments = Vec::new();
        for item in iter::once(items.call_item.as_ref())
            .chain(items.call_items_list.iter().map(|p| p.call_item.as_ref()))
        {
            let mut value = self.lower_expression(&item.expression);
            if let Some(tail) = &item.call_item_opt0 {
                let position = value.position();
                let parameters = match value {
                    Expression::Tuple { elements, .. } => elements,
                    single => vec![single],
                };
                let names = parameters
                    .into_iter()
                    .filter_map(|e| match e {
                        Expression::Name(name) => Some(name),
                        _ => {
                            self.syntax_error(e.position(), "expected a lambda parameter name");
                            None
                        }
                    })
                    .collect();
                value = Expression::Lambda {
                    position,
                    parameters: ast::LambdaParameters::Inferred(names),
                    body: Box::new(self.lower_expression(&tail.inferred_body.expression)),
                };
            }
            if let Some(label) = &item.call_item_opt {
                let key = self.lexeme(&label.argument_label.identifier.identifier);
                if keywords.iter().any(|k| k.text == key.text) {
                    self.syntax_error(
                        key.position,
                        format!("duplicate named argument '{}'", key.text),
                    );
                }
                keywords.push(key);
            } else if !keywords.is_empty() {
                self.syntax_error(
                    value.position(),
                    "positional argument follows a named argument",
                );
            }
            arguments.push(value);
        }
        (arguments, keywords)
    }

    pub(super) fn lower_arguments(&self, arguments: &Arguments<'_>) -> Vec<Expression> {
        iter::once(arguments.expression.as_ref())
            .chain(
                arguments
                    .arguments_list
                    .iter()
                    .map(|item| item.expression.as_ref()),
            )
            .map(|argument| self.lower_expression(argument))
            .collect()
    }
}
