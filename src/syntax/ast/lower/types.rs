use super::*;

impl Lowering<'_, '_> {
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
                let mut name = self.lexeme(&node.identifier.identifier);
                for path in &node.named_type_list {
                    name.text.push_str("::");
                    name.text.push_str(self.cst.text(path.member.as_ref()));
                }
                TypeName {
                    name,
                    arguments: node
                        .named_type_opt
                        .as_ref()
                        .map(|p| self.lower_type_list(&p.type_list))
                        .unwrap_or_default(),
                }
            }
            CstTypeName::StaticArrayType(node) => {
                let array = &node.static_array_type;
                TypeName {
                    name: Lexeme {
                        text: "StaticArray".into(),
                        position: self.position(&array.l_bracket),
                    },
                    arguments: vec![
                        self.lower_type_name(&array.element),
                        self.lower_type_name(&array.length),
                    ],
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
