use super::*;

impl Lowering<'_, '_> {
    pub(super) fn pattern(&self, pattern: &CstPattern<'_>) -> ast::Pattern {
        let first = self.pattern_atom(&pattern.pattern_atom);
        if pattern.pattern_list.is_empty() {
            return first;
        }
        ast::Pattern::Or(
            iter::once(first)
                .chain(
                    pattern
                        .pattern_list
                        .iter()
                        .map(|part| self.pattern_atom(&part.pattern_atom)),
                )
                .collect(),
        )
    }

    fn payload_pattern(
        &self,
        payload: &crate::syntax::parser::rusk_grammar_trait::PayloadPattern<'_>,
    ) -> Vec<ast::Pattern> {
        let Some(part) = &payload.payload_pattern_opt else {
            return Vec::new();
        };
        let mut fields = vec![self.pattern(&part.pattern)];
        if let Some(rest) = &part.payload_pattern_opt0 {
            let tail = &rest.pattern_tail;
            fields.extend(
                iter::once(tail.pattern.as_ref())
                    .chain(tail.pattern_tail_list.iter().map(|p| p.pattern.as_ref()))
                    .map(|p| self.pattern(p)),
            );
        }
        fields
    }

    pub(super) fn tuple_pattern(
        &self,
        first: &CstPattern<'_>,
        tail: &crate::syntax::parser::rusk_grammar_trait::PatternTail<'_>,
    ) -> ast::Pattern {
        let items = [first, tail.pattern.as_ref()]
            .into_iter()
            .chain(tail.pattern_tail_list.iter().map(|p| p.pattern.as_ref()))
            .map(|p| self.pattern(p))
            .collect();
        ast::Pattern::Tuple(items)
    }

    fn pattern_atom(&self, pattern: &PatternAtom<'_>) -> ast::Pattern {
        match pattern {
            PatternAtom::GroupedPattern(part) => {
                let p = &part.grouped_pattern;
                let Some(group) = &p.grouped_pattern_opt else {
                    return ast::Pattern::Literal(Expression::Unit(self.position(&p.l_paren)));
                };
                match &group.grouped_pattern_opt0 {
                    Some(tail) => self.tuple_pattern(&group.pattern, &tail.pattern_tail),
                    None => self.pattern(&group.pattern),
                }
            }
            PatternAtom::Literal(part) => ast::Pattern::Literal(self.lower_literal(&part.literal)),
            PatternAtom::NegativePattern(part) => {
                let p = &part.negative_pattern;
                ast::Pattern::Literal(Expression::Negate {
                    operator: self.lexeme(&p.minus),
                    operand: Box::new(Expression::Number(
                        self.lexeme(&p.number_literal.number_literal),
                    )),
                })
            }
            PatternAtom::NamedPattern(part) => {
                let p = &part.named_pattern;
                use crate::syntax::parser::rusk_grammar_trait::{PatternBody, PatternSuffix};
                let name = self.lexeme(&p.identifier.identifier);
                let Some(part) = &p.named_pattern_opt else {
                    return ast::Pattern::Named(name, None);
                };
                let typed = match part.pattern_suffix.as_ref() {
                    PatternSuffix::PayloadPattern(part) => {
                        return ast::Pattern::Named(
                            name,
                            Some(self.payload_pattern(&part.payload_pattern)),
                        );
                    }
                    PatternSuffix::TypedPattern(part) => &part.typed_pattern,
                };
                let owner = TypeName {
                    name,
                    arguments: typed
                        .typed_pattern_opt
                        .as_ref()
                        .map_or_else(Vec::new, |a| self.type_arguments(&a.type_arguments)),
                };
                match typed.pattern_body.as_ref() {
                    PatternBody::VariantPattern(part) => {
                        let v = &part.variant_pattern;
                        ast::Pattern::Variant {
                            owner,
                            variant: self.lexeme(&v.variant.identifier),
                            payload: v.variant_pattern_opt.as_ref().map_or_else(Vec::new, |p| {
                                self.payload_pattern(&p.payload_pattern)
                            }),
                        }
                    }
                    PatternBody::RecordPattern(part) => {
                        let fields = self.record_pattern_fields(&part.record_pattern);
                        ast::Pattern::Record { owner, fields }
                    }
                }
            }
        }
    }

    fn record_pattern_fields(
        &self,
        record: &crate::syntax::parser::rusk_grammar_trait::RecordPattern<'_>,
    ) -> Vec<ast::PatternField> {
        use crate::syntax::parser::rusk_grammar_trait::RecordPatternField;
        record
            .record_pattern_opt
            .iter()
            .flat_map(|p| {
                let fields = &p.record_pattern_fields;
                iter::once(fields.record_pattern_field.as_ref()).chain(
                    fields
                        .record_pattern_fields_list
                        .iter()
                        .map(|p| p.record_pattern_field.as_ref()),
                )
            })
            .map(|entry| match entry {
                RecordPatternField::RangeDots(r) => {
                    ast::PatternField::Rest(self.position(&r.range_dots.range_dots))
                }
                RecordPatternField::FieldPattern(f) => {
                    let field = &f.field_pattern;
                    let name = self.lexeme(&field.identifier.identifier);
                    let inner = field.field_pattern_opt.as_ref().map_or_else(
                        || ast::Pattern::Named(name.clone(), None),
                        |p| self.pattern(&p.pattern),
                    );
                    ast::PatternField::Field(name, Box::new(inner))
                }
            })
            .collect()
    }
}
