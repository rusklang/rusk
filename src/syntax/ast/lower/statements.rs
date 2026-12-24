use super::*;

impl Lowering<'_, '_> {
    pub(super) fn lower_statement(&self, statement: &CstStatement<'_>) -> Statement {
        match statement {
            CstStatement::CommonStatement(item) => self.lower_common(&item.common_statement),
            CstStatement::MatchStatement(node) => {
                let m = &node.match_statement;
                Statement::Match(ast::Match {
                    position: self.position(&m.match_keyword.match_keyword),
                    subject: Box::new(self.lower_expression(&m.expression)),
                    arms: m
                        .match_statement_list
                        .iter()
                        .map(|part| {
                            let arm = &part.statement_arm;
                            (
                                self.guarded_pattern(
                                    &arm.arm_head.pattern,
                                    &arm.arm_head.pattern_guard,
                                ),
                                self.lower_block(&arm.block),
                            )
                        })
                        .collect(),
                })
            }
            CstStatement::TupleAssignment(node) => {
                let node = &node.tuple_assignment;
                let mut writes = Vec::new();
                let pattern = self.assignment_pattern(&node.tuple_places, &mut writes);
                writes.insert(
                    0,
                    Statement::Let {
                        pattern,
                        failure: None,
                        ty: None,
                        value: self.lower_expression(&node.expression),
                    },
                );
                Statement::Block(writes)
            }
            CstStatement::PlaceStatement(statement) => {
                let statement = &statement.place_statement;
                let name = self.lexeme(&statement.identifier.identifier);
                let indices: Vec<_> = self
                    .chain(name.position, &statement.place_statement_list)
                    .iter()
                    .map(|part| self.projection(&part.place_step))
                    .collect();
                let assignment = match statement.place_action.as_ref() {
                    PlaceAction::AssignValue(action) => &action.assign_value,
                    PlaceAction::CallChain(action) => {
                        let chain = &action.call_chain;
                        let direct = indices.is_empty();
                        let position = name.position;
                        let receiver =
                            indices
                                .into_iter()
                                .fold(Expression::Name(name), |value, part| match part {
                                    ast::Projection::Index(position, index) => Expression::Index {
                                        position,
                                        vector: Box::new(value),
                                        index: Box::new(index),
                                    },
                                    ast::Projection::Field(name) => Expression::Field {
                                        receiver: Box::new(value),
                                        name,
                                    },
                                });
                        let mut value = match chain.call_start.as_ref() {
                            CallStart::MethodCall(action) => Expression::Call(
                                self.lower_method_call(receiver, &action.method_call),
                            ),
                            CallStart::NamedCall(action) => {
                                let args = &action.named_call;
                                let receiver = if args.named_call_opt.is_some()
                                    || args.named_call_opt0.is_some()
                                {
                                    if let Expression::Name(name) = receiver {
                                        let types = args
                                            .named_call_opt
                                            .as_ref()
                                            .map_or_else(Vec::new, |p| {
                                                self.type_arguments(&p.type_arguments)
                                            });
                                        if let Some(member) = &args.named_call_opt0 {
                                            Expression::Variant {
                                                owner: TypeName {
                                                    name,
                                                    arguments: types,
                                                },
                                                variant: self.lexeme(
                                                    &member.variant_constructor.variant.identifier,
                                                ),
                                                invocation: None,
                                                payload: Vec::new(),
                                            }
                                        } else {
                                            Expression::SpecializedFunction(name, types)
                                        }
                                    } else {
                                        self.syntax_error(
                                            position,
                                            "type arguments require a named function",
                                        );
                                        receiver
                                    }
                                } else {
                                    receiver
                                };
                                self.application(receiver, &args.call_body, direct)
                            }
                        };
                        for tail in self.chain(position, &chain.call_chain_list) {
                            value = self.postfix_part(value, &tail.postfix_part, false);
                        }
                        return match self.checked_expression(value) {
                            Expression::Call(call) => Statement::Call(call),
                            qualified @ Expression::Variant {
                                invocation: Some(_),
                                ..
                            } => Statement::Discard(qualified),
                            value => {
                                self.syntax_error(
                                    position,
                                    "expected a call at the end of the statement",
                                );
                                Statement::Discard(value)
                            }
                        };
                    }
                };
                let compound = self.compound(&assignment.assignment_operator);
                let value = self.assignment_expression(&assignment.expression, true);
                Statement::Assign(ast::Assignment {
                    name,
                    indices,
                    compound,
                    value,
                })
            }
            CstStatement::BlockStatement(statement) => {
                Statement::Block(self.lower_block(&statement.block_statement.block))
            }
            CstStatement::IfStatement(statement) => {
                self.lower_if_statement(&statement.if_statement)
            }
        }
    }

    fn lower_common(&self, statement: &CommonStatement<'_>) -> Statement {
        match statement {
            CommonStatement::FunctionDeclaration(item) => {
                Statement::Function(Box::new(self.lower_function(&item.function_declaration)))
            }
            CommonStatement::StructDeclaration(item) => {
                Statement::TypeDeclaration(self.struct_declaration(&item.struct_declaration))
            }
            CommonStatement::EnumDeclaration(item) => {
                Statement::TypeDeclaration(self.enum_declaration(&item.enum_declaration))
            }
            CommonStatement::TypeAlias(item) => Statement::TypeDeclaration(ast::TypeDeclaration {
                access: crate::types::RecordAccess::Public,
                derives: Vec::new(),
                name: self.lexeme(&item.type_alias.name.identifier),
                definition: ast::TypeDefinition::Alias(
                    self.lower_type_name(&item.type_alias.target),
                ),
            }),
            CommonStatement::Declaration(statement) => {
                let decl = &statement.declaration;
                let pattern = self.pattern(&decl.pattern);
                let ty = decl
                    .declaration_opt
                    .as_ref()
                    .map(|part| self.lower_type_name(&part.annotation.type_name));
                let Some(part) = &decl.declaration_opt0 else {
                    return Statement::Uninitialized {
                        pattern,
                        annotation: ty,
                    };
                };
                let init = &part.initializer;
                Statement::Let {
                    pattern,
                    ty,
                    value: self.lower_expression(&init.expression),
                    failure: init
                        .declaration_end
                        .declaration_end_opt
                        .as_ref()
                        .map(|part| {
                            (
                                self.position(&part.else_keyword.else_keyword),
                                self.lower_block(&part.block),
                            )
                        }),
                }
            }
            CommonStatement::Output(statement) => Statement::Write(
                statement
                    .output
                    .output_opt
                    .as_ref()
                    .map_or_else(Vec::new, |output| self.lower_arguments(&output.arguments)),
                match statement.output.output_keyword.output_keyword.text() {
                    "wt" => ast::OutputMode::Line,
                    "wr" => ast::OutputMode::Raw,
                    "wf" => ast::OutputMode::FlushLine,
                    _ => unreachable!("the grammar restricts output keywords"),
                },
            ),
            CommonStatement::ReturnStatement(statement) => {
                let statement = &statement.return_statement;
                Statement::Return {
                    keyword: self.lexeme(&statement.return_keyword.return_keyword),
                    value: statement
                        .return_statement_opt
                        .as_ref()
                        .map(|part| self.lower_expression(&part.expression)),
                }
            }
            CommonStatement::Input(statement) => {
                let bindings = &statement.input.input_bindings;
                let inputs = iter::once(bindings.input_binding.as_ref())
                    .chain(
                        bindings
                            .input_bindings_list
                            .iter()
                            .map(|item| item.input_binding.as_ref()),
                    )
                    .flat_map(|binding| {
                        iter::once(binding.input_target.as_ref())
                            .chain(
                                binding
                                    .input_binding_list
                                    .iter()
                                    .map(|item| item.input_target.as_ref()),
                            )
                            .map(|target| {
                                self.lower_input_target(
                                    target,
                                    Some(self.lower_type_name(&binding.ty)),
                                )
                            })
                    })
                    .collect();
                Statement::Read(inputs)
            }
            CommonStatement::ReadInto(statement) => {
                let read = &statement.read_into;
                Statement::Read(
                    iter::once(read.input_target.as_ref())
                        .chain(
                            read.read_into_list
                                .iter()
                                .map(|part| part.input_target.as_ref()),
                        )
                        .map(|target| self.lower_input_target(target, None))
                        .collect(),
                )
            }
            CommonStatement::Iteration(part) => {
                let iteration = &part.iteration;
                let label = iteration
                    .iteration_opt
                    .as_ref()
                    .map(|part| self.lexeme(&part.loop_label.loop_label_name.loop_label_name));
                self.lower_loop(label, &iteration.loop_form)
            }
            CommonStatement::BreakStatement(statement) => Statement::Break(
                self.position(&statement.break_statement.break_keyword.break_keyword),
                statement
                    .break_statement
                    .break_statement_opt
                    .as_ref()
                    .map(|part| self.lexeme(&part.identifier.identifier)),
            ),
            CommonStatement::ContinueStatement(statement) => Statement::Continue(
                self.position(
                    &statement
                        .continue_statement
                        .continue_keyword
                        .continue_keyword,
                ),
                statement
                    .continue_statement
                    .continue_statement_opt
                    .as_ref()
                    .map(|part| self.lexeme(&part.identifier.identifier)),
            ),
        }
    }

    pub(super) fn lower_block(&self, block: &Block<'_>) -> Vec<Statement> {
        self.leading_loop(&block.block_head)
            .into_iter()
            .chain(
                block
                    .block_list
                    .iter()
                    .map(|item| self.lower_statement(&item.statement)),
            )
            .collect()
    }

    fn leading_loop(&self, head: &BlockHead<'_>) -> Option<Statement> {
        match head {
            BlockHead::LabelledBlockHead(p) => {
                let prefix = &p.labelled_block_head;
                let label = self.lexeme(&prefix.loop_label.loop_label_name.loop_label_name);
                Some(self.lower_loop(Some(label), &prefix.loop_form))
            }
            _ => None,
        }
    }

    fn lower_input_target(&self, target: &InputTarget<'_>, ty: Option<TypeName>) -> InputBinding {
        let (lengths, keywords) = target
            .input_target_opt
            .as_ref()
            .map_or_else(Default::default, |p| {
                self.call_items(&p.input_length.call_items)
            });
        InputBinding {
            name: self.lexeme(&target.name.identifier),
            ty,
            lengths,
            keywords,
        }
    }

    pub(super) fn lower_value_block(&self, block: &ValueBlock<'_>) -> Expression {
        let position = match block.block_head.as_ref() {
            BlockHead::PlainBrace(part) => self.position(&part.plain_brace.plain_brace),
            BlockHead::LabelledBlockHead(part) => {
                self.position(&part.labelled_block_head.record_brace.plain_brace)
            }
        };
        let mut statements: Vec<_> = self.leading_loop(&block.block_head).into_iter().collect();
        let mut items = block.value_items.as_ref();
        let tail = loop {
            statements.extend(
                items
                    .value_items_list
                    .iter()
                    .map(|item| self.lower_common(&item.common_statement)),
            );
            let Some(item) = &items.value_items_opt else {
                break Expression::Unit(position);
            };
            let expr =
                self.assignment_expression(&item.expression, item.value_items_opt0.is_some());
            let Some(rest) = &item.value_items_opt0 else {
                break expr;
            };
            statements.push(Statement::Discard(expr));
            items = &rest.discarded_value.value_items;
        };
        if statements.is_empty() {
            tail
        } else {
            Expression::Block {
                position,
                statements,
                tail: Box::new(tail),
            }
        }
    }
    pub(super) fn struct_declaration(
        &self,
        decl: &crate::syntax::parser::rusk_grammar_trait::StructDeclaration<'_>,
    ) -> ast::TypeDeclaration {
        ast::TypeDeclaration {
            derives: Vec::new(),
            access: crate::types::RecordAccess::Public,
            name: self.lexeme(&decl.name.identifier),
            definition: ast::TypeDefinition::Record {
                parameters: decl
                    .struct_declaration_opt
                    .as_ref()
                    .map_or_else(Vec::new, |p| self.type_parameters(&p.type_parameters)),
                fields: decl
                    .struct_declaration_list
                    .iter()
                    .map(|item| {
                        let field = &item.struct_field;
                        (
                            self.lexeme(&field.name.identifier),
                            self.lower_type_name(&field.ty),
                        )
                    })
                    .collect(),
            },
        }
    }
    pub(super) fn enum_declaration(
        &self,
        decl: &crate::syntax::parser::rusk_grammar_trait::EnumDeclaration<'_>,
    ) -> ast::TypeDeclaration {
        let parameters = decl
            .enum_declaration_opt
            .as_ref()
            .map_or_else(Vec::new, |p| self.type_parameters(&p.type_parameters));
        let variants = decl
            .enum_declaration_opt0
            .iter()
            .flat_map(|part| {
                let items = &part.enum_variants;
                iter::once(items.enum_variant.as_ref()).chain(
                    items
                        .enum_variants_list
                        .iter()
                        .map(|part| part.enum_variant.as_ref()),
                )
            })
            .map(|item| {
                let fields = item
                    .enum_variant_opt
                    .iter()
                    .flat_map(|p| p.enum_variant_opt0.iter())
                    .flat_map(|p| self.lower_type_list(&p.type_list))
                    .collect();
                (self.lexeme(&item.identifier.identifier), fields)
            })
            .collect();
        ast::TypeDeclaration {
            derives: Vec::new(),
            access: crate::types::RecordAccess::Public,
            name: self.lexeme(&decl.name.identifier),
            definition: ast::TypeDefinition::Enum {
                parameters,
                variants,
            },
        }
    }
}
