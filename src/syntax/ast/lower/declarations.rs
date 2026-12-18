use super::*;

impl Lowering<'_, '_> {
    fn parameters(
        &self,
        list: &crate::syntax::parser::rusk_grammar_trait::FunctionParameters<'_>,
    ) -> Vec<TypedBinding> {
        use crate::syntax::parser::rusk_grammar_trait::ParameterSlot;
        let mut parameters = Vec::new();
        let mut marker = None;
        for slot in iter::once(list.parameter_slot.as_ref()).chain(
            list.function_parameters_list
                .iter()
                .map(|item| item.parameter_slot.as_ref()),
        ) {
            match slot {
                ParameterSlot::Star(part) => {
                    let pos = self.position(&part.star.star);
                    if marker.replace(pos).is_some() {
                        self.syntax_error(pos, "duplicate named parameter marker");
                    }
                }
                ParameterSlot::ParameterValue(part) => {
                    let part = &part.parameter_value;
                    let mut binding = self.binding(&part.typed_binding);
                    binding.named = marker.is_some();
                    binding.default = part
                        .parameter_value_opt
                        .as_ref()
                        .map(|p| self.lower_expression(&p.parameter_default.expression));
                    if !binding.named && binding.default.is_some() {
                        self.syntax_error(
                            binding.name.position,
                            "only named parameters can have a default",
                        );
                    }
                    parameters.push(binding);
                }
            }
        }
        if let Some(pos) = marker
            && !parameters.last().is_some_and(|p| p.named)
        {
            self.syntax_error(pos, "expected a named parameter after '*'");
        }
        parameters
    }

    pub(super) fn lower_function(&self, function: &FunctionDeclaration<'_>) -> Function {
        let parameters = function
            .function_declaration_opt0
            .as_ref()
            .map_or_else(Vec::new, |part| self.parameters(&part.function_parameters));
        Function {
            origin: ast::FunctionOrigin::User,
            name: self.lexeme(&function.name.identifier),
            parameters,
            type_parameters: function
                .function_declaration_opt
                .as_ref()
                .map_or_else(Vec::new, |part| self.type_parameters(&part.type_parameters)),
            result: function
                .function_declaration_opt1
                .as_ref()
                .map(|part| self.lower_type_name(&part.function_result.type_name)),
            body: self.lower_block(&function.body),
        }
    }

    pub(super) fn type_parameters(
        &self,
        params: &TypeParameters<'_>,
    ) -> Vec<ast::GenericParameter> {
        iter::once(params.generic_parameter.as_ref())
            .chain(
                params
                    .type_parameters_list
                    .iter()
                    .map(|p| p.generic_parameter.as_ref()),
            )
            .map(|p| ast::GenericParameter {
                name: self.lexeme(&p.name.identifier),
                kind: p
                    .generic_parameter_opt
                    .as_ref()
                    .map(|k| self.lexeme(&k.kind.identifier)),
            })
            .collect()
    }

    pub(super) fn lower_bindings(&self, bindings: &Bindings<'_>) -> Vec<TypedBinding> {
        iter::once(bindings.typed_binding.as_ref())
            .chain(
                bindings
                    .bindings_list
                    .iter()
                    .map(|item| item.typed_binding.as_ref()),
            )
            .map(|binding| self.binding(binding))
            .collect()
    }

    fn binding(
        &self,
        binding: &crate::syntax::parser::rusk_grammar_trait::TypedBinding<'_>,
    ) -> TypedBinding {
        TypedBinding {
            by_ref: binding.typed_binding_opt.is_some(),
            name: self.lexeme(&binding.name.identifier),
            ty: self.lower_type_name(&binding.ty),
            named: false,
            default: None,
        }
    }

    pub(super) fn lower_type_list(
        &self,
        list: &crate::syntax::parser::rusk_grammar_trait::TypeList<'_>,
    ) -> Vec<TypeName> {
        iter::once(list.type_name.as_ref())
            .chain(list.type_list_list.iter().map(|r| r.type_name.as_ref()))
            .map(|t| self.lower_type_name(t))
            .collect()
    }

    pub(super) fn lower_type_name(&self, name: &CstTypeName<'_>) -> TypeName {
        let ty = match name {
            CstTypeName::TrueLiteral(node) => TypeName {
                name: self.lexeme(&node.true_literal.true_literal),
                arguments: Vec::new(),
            },
            CstTypeName::FalseLiteral(node) => TypeName {
                name: self.lexeme(&node.false_literal.false_literal),
                arguments: Vec::new(),
            },
            CstTypeName::NumberLiteral(node) => TypeName {
                name: self.lexeme(&node.number_literal.number_literal),
                arguments: Vec::new(),
            },
            CstTypeName::NegativePattern(node) => {
                let token = &node.negative_pattern.number_literal.number_literal;
                let mut name = self.lexeme(token);
                name.text.insert(0, '-');
                name.position = self.position(&node.negative_pattern.minus);
                TypeName {
                    name,
                    arguments: Vec::new(),
                }
            }
            CstTypeName::NamedType(node) => {
                let node = &node.named_type;
                TypeName {
                    name: self.lexeme(&node.identifier.identifier),
                    arguments: node
                        .named_type_opt
                        .as_ref()
                        .map(|p| self.lower_type_list(&p.type_list))
                        .unwrap_or_default(),
                }
            }
            CstTypeName::TupleType(node) => {
                let node = &node.tuple_type;
                let mut arguments = vec![self.lower_type_name(&node.type_name)];
                arguments.extend(self.lower_type_list(&node.type_list));
                TypeName {
                    name: Lexeme {
                        text: "Tuple".into(),
                        position: self.position(&node.l_paren),
                    },
                    arguments,
                }
            }
        };
        if ty.name.text == "Tuple" && ty.arguments.len() >= 2 {
            self.tuple_arities.borrow_mut().insert(ty.arguments.len());
        }
        ty
    }

    pub(super) fn lower_type_arguments(&self, args: &CallArguments<'_>) -> Vec<TypeName> {
        args.call_arguments_opt
            .as_ref()
            .map_or_else(Vec::new, |part| self.type_arguments(&part.type_arguments))
    }

    pub(super) fn type_arguments(&self, types: &TypeArguments<'_>) -> Vec<TypeName> {
        iter::once(types.type_name.as_ref())
            .chain(
                types
                    .type_arguments_list
                    .iter()
                    .map(|item| item.type_name.as_ref()),
            )
            .map(|ty| self.lower_type_name(ty))
            .collect()
    }
}
