//! Match type and constant parameters and substitute known arguments.
use super::{ArgumentPattern, GenericArgument, Layer, Pattern, Type};

pub(in crate::hir::thir) fn bind(
    slot: &mut Option<GenericArgument>,
    value: GenericArgument,
) -> bool {
    if let Some(known) = slot {
        return *known == value;
    }
    *slot = Some(value);
    true
}

impl ArgumentPattern {
    fn substitute(&self, bindings: &[Option<GenericArgument>]) -> Option<GenericArgument> {
        match self {
            Self::Type(p) => p.substitute(bindings).map(GenericArgument::Type),
            Self::Constant(value) => Some(GenericArgument::Constant(value.clone())),
            Self::Parameter(i) => bindings[*i].clone(),
            Self::Projected(p) => p.resolve(bindings),
        }
    }

    fn infer(&self, value: &GenericArgument, bindings: &mut [Option<GenericArgument>]) -> bool {
        match (self, value) {
            (Self::Type(p), GenericArgument::Type(t)) => p.infer(t.clone(), bindings),
            (Self::Projected(_), GenericArgument::Constant(_)) => true,
            (Self::Constant(a), GenericArgument::Constant(b)) => a == b,
            (Self::Parameter(i), GenericArgument::Constant(_)) => {
                bind(&mut bindings[*i], value.clone())
            }
            _ => false,
        }
    }
}

impl Pattern {
    pub(in crate::hir) fn substitute(&self, types: &[Option<GenericArgument>]) -> Option<Type> {
        match self {
            Self::Concrete(ty) => Some(ty.clone()),
            Self::Projected { projection, layers } => Some(Layer::wrap_all(
                layers,
                projection.resolve(types)?.ty()?.clone(),
            )),
            Self::Aggregate {
                record,
                fields,
                layers,
            } => {
                let base = match record {
                    Some(definition) => Type::Record {
                        definition: definition.clone(),
                        arguments: fields
                            .iter()
                            .map(|p| p.substitute(types))
                            .collect::<Option<_>>()?,
                    },
                    None => Type::Tuple(
                        fields
                            .iter()
                            .map(|field| {
                                let ArgumentPattern::Type(pattern) = field else {
                                    return None;
                                };
                                pattern.substitute(types)
                            })
                            .collect::<Option<_>>()?,
                    ),
                };
                Some(Layer::wrap_all(layers, base))
            }
            Self::Parameter { index, layers } => Some(Layer::wrap_all(
                layers,
                types[*index].as_ref()?.ty()?.clone(),
            )),
        }
    }

    // For an associated call the owner is already known exactly. Inference
    // alone does not check the concrete parts of the pattern.
    pub(in crate::hir::thir) fn matches_owner(
        &self,
        owner: &Type,
        types: &mut [Option<GenericArgument>],
    ) -> bool {
        self.infer(owner.clone(), types) && self.substitute(types).as_ref() == Some(owner)
    }

    // This pass only gathers bindings. Concrete positions are checked against
    // the substituted type by the caller. Discard this candidate's bindings on failure.
    pub(in crate::hir::thir) fn infer(
        &self,
        mut actual: Type,
        types: &mut [Option<GenericArgument>],
    ) -> bool {
        let layers = match self {
            Self::Concrete(_) | Self::Projected { .. } => return true,
            Self::Aggregate { layers, .. } | Self::Parameter { layers, .. } => layers,
        };
        for layer in layers {
            let Some(inner) = layer.inner(actual) else {
                return false;
            };
            actual = inner;
        }
        match self {
            Self::Parameter { index, .. } => {
                bind(&mut types[*index], GenericArgument::Type(actual))
            }
            Self::Aggregate { record, fields, .. } => {
                let items = match (record, actual) {
                    (None, Type::Tuple(items)) => {
                        return fields.len() == items.len()
                            && fields
                                .iter()
                                .zip(items.iter())
                                .all(|(field, ty)| match field {
                                    ArgumentPattern::Type(pattern) => {
                                        pattern.infer(ty.clone(), types)
                                    }
                                    _ => false,
                                });
                    }
                    (
                        Some(expected),
                        Type::Record {
                            definition,
                            arguments,
                        },
                    ) if expected == &definition => arguments,
                    _ => return false,
                };
                fields.len() == items.len()
                    && fields
                        .iter()
                        .zip(items.iter())
                        .all(|(p, t)| p.infer(t, types))
            }
            Self::Concrete(_) | Self::Projected { .. } => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hir::types::Constant;

    #[test]
    fn nested_tuple_inference_round_trips_and_rejects_conflicting_bindings() {
        let parameter = Pattern::Parameter {
            index: 0,
            layers: vec![Layer::Vector],
        };
        let pair = Pattern::tuple(vec![parameter.clone(), parameter.optional()]);
        let vector = Type::vector_of(Type::Bool);
        let actual = Type::Tuple([vector.clone(), Type::option_of(vector)].into());
        let mut types = [None];
        assert_eq!(pair.substitute(&types), None);
        assert!(pair.infer(actual.clone(), &mut types));
        assert_eq!(types, [Some(GenericArgument::Type(Type::Bool))]);
        assert_eq!(pair.substitute(&types), Some(actual));
        let mismatch = Type::Tuple(
            [
                Type::vector_of(Type::Bool),
                Type::option_of(Type::vector_of(Type::Int)),
            ]
            .into(),
        );
        assert!(!pair.infer(mismatch, &mut types));
        assert_eq!(types, [Some(GenericArgument::Type(Type::Bool))]);
    }

    #[test]
    fn constant_parameter_cannot_be_rebound_or_inferred_from_a_type() {
        let parameter = ArgumentPattern::Parameter(0);
        let four = GenericArgument::Constant(Constant::Int(4));
        let mut types = [None];
        assert!(!parameter.infer(&GenericArgument::Type(Type::Int), &mut types));
        assert!(parameter.infer(&four, &mut types));
        assert!(parameter.infer(&four, &mut types));
        assert!(!parameter.infer(&GenericArgument::Constant(Constant::Int(5)), &mut types));
        assert_eq!(parameter.substitute(&types), Some(four));
    }
}
