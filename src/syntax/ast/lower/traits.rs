use super::*;
use crate::syntax::parser::rusk_grammar_trait as cst;
use ast::{AssociatedItem, Contract, ContractHead, Predicate, TraitBound};

impl Lowering<'_, '_> {
    pub(super) fn derived_type(&self, node: &cst::DerivedType<'_>) -> ast::TypeDeclaration {
        let mut decl = match node.derived_type_group.as_ref() {
            cst::DerivedTypeGroup::StructDeclaration(s) => {
                self.struct_declaration(&s.struct_declaration)
            }
            cst::DerivedTypeGroup::EnumDeclaration(e) => self.enum_declaration(&e.enum_declaration),
        };
        for attr in iter::once(node.derive_attribute.as_ref()).chain(
            node.derived_type_list
                .iter()
                .map(|a| a.derive_attribute.as_ref()),
        ) {
            let name = self.lexeme(&attr.identifier.identifier);
            if name.text != "derive" {
                self.syntax_error(name.position, "expected derive attribute");
            }
            decl.derives.push(self.lexeme(&attr.identifier0.identifier));
            decl.derives.extend(
                attr.derive_attribute_list
                    .iter()
                    .map(|a| self.lexeme(&a.identifier.identifier)),
            );
        }
        decl
    }

    pub(super) fn predicates(&self, node: &cst::WhereClause<'_>) -> Vec<Predicate> {
        iter::once(node.predicate.as_ref())
            .chain(node.where_clause_list.iter().map(|p| p.predicate.as_ref()))
            .map(|p| Predicate {
                subject: self.lower_type_name(&p.type_name),
                bounds: self.bounds(&p.bounds),
            })
            .collect()
    }

    pub(super) fn bounds(&self, node: &cst::Bounds<'_>) -> Vec<TraitBound> {
        iter::once(node.trait_bound.as_ref())
            .chain(node.bounds_list.iter().map(|p| p.trait_bound.as_ref()))
            .map(|b| self.trait_bound(b))
            .collect()
    }

    fn trait_bound(&self, b: &cst::TraitBound<'_>) -> TraitBound {
        let mut bound = TraitBound {
            name: self.lexeme(&b.identifier.identifier),
            arguments: Vec::new(),
            bindings: Vec::new(),
        };
        let Some(args) = &b.trait_bound_opt else {
            return bound;
        };
        let rest = args
            .trait_bound_opt_list
            .iter()
            .map(|a| a.bound_argument.as_ref());
        for arg in iter::once(args.bound_argument.as_ref()).chain(rest) {
            let ty = self.lower_type_name(&arg.type_name);
            if let Some(binding) = &arg.bound_argument_opt {
                let simple = matches!(arg.type_name.as_ref(), CstTypeName::NamedType(n)
                    if n.named_type.named_type_opt.is_none() && n.named_type.named_type_list.is_empty());
                if !simple {
                    self.syntax_error(ty.name.position, "expected associated item name");
                }
                bound
                    .bindings
                    .push((ty.name, self.lower_type_name(&binding.value)));
            } else {
                if !bound.bindings.is_empty() {
                    self.syntax_error(
                        ty.name.position,
                        "positional argument after associated binding",
                    );
                }
                bound.arguments.push(ty);
            }
        }
        bound
    }

    pub(super) fn trait_declaration(&self, node: &cst::TraitDeclaration<'_>) -> Contract {
        Contract {
            position: self.position(&node.name.identifier),
            head: ContractHead::Trait {
                name: self.lexeme(&node.name.identifier),
                parents: node
                    .trait_declaration_opt0
                    .as_ref()
                    .map_or_else(Vec::new, |p| self.bounds(&p.bounds)),
            },
            parameters: node
                .trait_declaration_opt
                .as_ref()
                .map_or_else(Vec::new, |p| self.type_parameters(&p.type_parameters)),
            predicates: node
                .trait_declaration_opt1
                .as_ref()
                .map_or_else(Vec::new, |p| self.predicates(&p.where_clause)),
            items: node
                .trait_declaration_list
                .iter()
                .map(|i| self.associated_item(&i.associated_item))
                .collect(),
        }
    }

    pub(super) fn implementation(&self, node: &cst::Implementation<'_>) -> Contract {
        let head = self.lower_type_name(&node.head);
        let (implemented, target) = match &node.implementation_opt0 {
            Some(t) => (Some(head), self.lower_type_name(&t.target)),
            None => (None, head),
        };
        Contract {
            position: self.position(&node.impl_keyword.impl_keyword),
            head: ContractHead::Impl {
                implemented,
                target,
            },
            parameters: node
                .implementation_opt
                .as_ref()
                .map_or_else(Vec::new, |p| self.type_parameters(&p.type_parameters)),
            predicates: node
                .implementation_opt1
                .as_ref()
                .map_or_else(Vec::new, |p| self.predicates(&p.where_clause)),
            items: node
                .implementation_list
                .iter()
                .map(|i| self.associated_item(&i.associated_item))
                .collect(),
        }
    }

    fn associated_item(&self, node: &cst::AssociatedItem<'_>) -> AssociatedItem {
        match node {
            cst::AssociatedItem::AssociatedType(t) => {
                let t = &t.associated_type;
                AssociatedItem::Type {
                    name: self.lexeme(&t.name.identifier),
                    bounds: t
                        .associated_type_opt
                        .as_ref()
                        .map_or_else(Vec::new, |b| self.bounds(&b.bounds)),
                    value: t
                        .associated_type_opt0
                        .as_ref()
                        .map(|v| self.lower_type_name(&v.type_name)),
                }
            }
            cst::AssociatedItem::AssociatedConstant(c) => {
                let c = &c.associated_constant;
                AssociatedItem::Constant {
                    name: self.lexeme(&c.name.identifier),
                    ty: self.lower_type_name(&c.type_name),
                    value: c
                        .associated_constant_opt
                        .as_ref()
                        .map(|v| Box::new(self.lower_expression(&v.expression))),
                }
            }
            cst::AssociatedItem::AssociatedFunction(f) => {
                let f = &f.associated_function;
                let body = match f.method_body.as_ref() {
                    cst::MethodBody::Block(b) => Some(self.lower_block(&b.block)),
                    cst::MethodBody::Semicolon(_) => None,
                };
                AssociatedItem::Function {
                    has_body: body.is_some(),
                    declaration: Box::new(Function {
                        name: self.lexeme(&f.name.identifier),
                        origin: ast::FunctionOrigin::User,
                        type_parameters: f
                            .associated_function_opt
                            .as_ref()
                            .map_or_else(Vec::new, |p| self.type_parameters(&p.type_parameters)),
                        parameters: f
                            .associated_function_opt0
                            .as_ref()
                            .map_or_else(Vec::new, |p| {
                                self.method_parameters(&p.method_parameters)
                            }),
                        result: f
                            .associated_function_opt1
                            .as_ref()
                            .map(|r| self.lower_type_name(&r.function_result.type_name)),
                        predicates: f
                            .associated_function_opt2
                            .as_ref()
                            .map_or_else(Vec::new, |p| self.predicates(&p.where_clause)),
                        body: body.unwrap_or_default().into(),
                    }),
                }
            }
        }
    }

    fn method_parameters(&self, node: &cst::MethodParameters<'_>) -> Vec<TypedBinding> {
        let mut params = Vec::new();
        let mut marker = None;
        match node.method_first.as_ref() {
            cst::MethodFirst::Star(s) => marker = Some(self.position(&s.star.star)),
            cst::MethodFirst::MethodBinding(b) => {
                let b = &b.method_binding;
                let name = self.lexeme(&b.name.identifier);
                let ty = if let Some(annotation) = &b.method_binding_opt0 {
                    if annotation.method_binding_opt1.is_some() {
                        self.syntax_error(
                            name.position,
                            "only named parameters can have a default",
                        );
                    }
                    self.lower_type_name(&annotation.type_name)
                } else {
                    if name.text != "self" {
                        self.syntax_error(name.position, "only self can omit its type");
                    }
                    TypeName {
                        name: Lexeme {
                            text: "Self".into(),
                            position: name.position,
                        },
                        arguments: Vec::new(),
                    }
                };
                params.push(TypedBinding {
                    name,
                    ty,
                    by_ref: b.method_binding_opt.is_some(),
                    named: false,
                    default: None,
                    default_names: None,
                });
            }
        }
        if let Some(rest) = &node.method_parameters_opt {
            params.extend(self.parameters(&rest.function_parameters, marker));
        } else if let Some(position) = marker {
            self.syntax_error(position, "expected a named parameter after '*'");
        }
        params
    }
}
