//! Infer one candidate at a time. Hints for argument lowering are provisional;
//! overload selection uses the actual argument types and checks every parameter.
use super::{Declaration, GenericArgument, Pattern, Type, ast};
use crate::hir::Value;

#[derive(Clone)]
pub(in crate::hir::thir) struct ArgumentType {
    pub(in crate::hir::thir) ty: Type,
    pub(in crate::hir::thir) inferable_depth: Option<usize>,
}

impl ArgumentType {
    pub(in crate::hir::thir) fn known(ty: Type) -> Self {
        Self {
            ty,
            inferable_depth: None,
        }
    }

    pub(in crate::hir::thir) fn from_value(value: &Value, locals: &[Type]) -> Self {
        Self {
            ty: value.ty(locals),
            inferable_depth: value
                .needs_vector_type()
                .then(|| value.minimum_vector_depth()),
        }
    }
}

pub(in crate::hir::thir) enum InferenceFailure {
    Argument(usize),
    Result,
    Unbound,
}

impl Declaration<'_> {
    pub(in crate::hir::thir) fn initial_types(
        &self,
        explicit: &[GenericArgument],
    ) -> Option<Vec<Option<GenericArgument>>> {
        let count = self.function.type_parameters.len();
        if explicit.is_empty() {
            Some(vec![None; count])
        } else if self.accepts_explicit(explicit) {
            Some(explicit.iter().cloned().map(Some).collect())
        } else {
            None
        }
    }

    pub(in crate::hir::thir) fn call_bindings(
        &self,
        explicit: &[GenericArgument],
        target: Option<&super::super::contracts::Target>,
    ) -> Option<Vec<Option<GenericArgument>>> {
        let mut types = self.initial_types(explicit)?;
        if let Some(super::super::contracts::Target::Implementation(_, bindings)) = target {
            for (p, slot) in self.function.type_parameters.iter().zip(&mut types) {
                if let Some(arg) = bindings.get(&p.name.position) {
                    if slot.as_ref().is_some_and(|old| old != arg) {
                        return None;
                    }
                    *slot = Some(arg.clone());
                }
            }
        }
        Some(types)
    }

    pub(in crate::hir::thir) fn argument_hints(
        &self,
        known: &[Option<Type>],
        keywords: &[ast::Lexeme],
        mut types: Vec<Option<GenericArgument>>,
        expected: Option<Type>,
    ) -> Option<Vec<Option<Type>>> {
        #[cfg(all(test, feature = "profile-hir"))]
        let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Infer);
        let order = self.argument_order(known.len(), keywords).ok()?;
        let result_directed = crate::hooks::result_directed(&self.function.name.text);
        if let Some(expected) = expected {
            if let Some(result) = &self.result {
                if !result.infer(expected.clone(), &mut types) {
                    return None;
                }
                if result_directed && result.substitute(&types).is_some_and(|ty| ty != expected) {
                    return None;
                }
            } else if result_directed {
                return None;
            }
        }
        for (&i, actual) in order.iter().zip(known) {
            let pattern = &self.parameters[i].0;
            if let Some(ty) = actual.clone()
                && (!pattern.infer(ty.clone(), &mut types)
                    || pattern.substitute(&types) != Some(ty))
            {
                return None;
            }
        }
        Some(
            order
                .iter()
                .map(|&i| self.parameters[i].0.substitute(&types))
                .collect(),
        )
    }

    pub(in crate::hir::thir) fn infer(
        &self,
        values: &[ArgumentType],
        order: &[usize],
        explicit: &[GenericArgument],
        expected: Option<Type>,
    ) -> Option<Vec<GenericArgument>> {
        self.infer_with_bindings(values, order, self.initial_types(explicit)?, expected)
    }

    pub(in crate::hir::thir) fn infer_with_bindings(
        &self,
        values: &[ArgumentType],
        order: &[usize],
        mut types: Vec<Option<GenericArgument>>,
        expected: Option<Type>,
    ) -> Option<Vec<GenericArgument>> {
        self.infer_into(values, order, &mut types, expected).ok()?;
        types.into_iter().collect()
    }

    // Retain partial bindings on rejection so diagnostics can reconstruct the
    // expected type without formatting strings during successful resolution.
    pub(in crate::hir::thir) fn infer_into(
        &self,
        values: &[ArgumentType],
        order: &[usize],
        types: &mut [Option<GenericArgument>],
        expected: Option<Type>,
    ) -> Result<(), InferenceFailure> {
        #[cfg(all(test, feature = "profile-hir"))]
        let _timer = crate::compiler::profile::enter(crate::compiler::profile::Phase::Infer);
        debug_assert_eq!(types.len(), self.function.type_parameters.len());
        debug_assert_eq!(values.len(), order.len());
        for (index, (&i, value)) in order.iter().zip(values).enumerate() {
            let pattern = &self.parameters[i].0;
            if value.inferable_depth.is_none() && !pattern.infer(value.ty.clone(), types) {
                return Err(InferenceFailure::Argument(index));
            }
        }
        // Result context fills missing parameters. Once the arguments determine
        // a specialization, its return type must not break an overload tie.
        if let (Some(pattern), Some(expected)) = (self.result.as_ref(), expected)
            && (crate::hooks::result_directed(&self.function.name.text)
                || types.iter().any(Option::is_none))
            && !pattern.infer(expected, types)
        {
            return Err(InferenceFailure::Result);
        }
        self.default_empty_vectors(values, order, types);
        for (index, (&i, value)) in order.iter().zip(values).enumerate() {
            let pattern = &self.parameters[i].0;
            let ty = pattern.substitute(types).ok_or(InferenceFailure::Unbound)?;
            if ty != value.ty
                && !value
                    .inferable_depth
                    .is_some_and(|min| ty.vector_depth() >= min)
            {
                return Err(InferenceFailure::Argument(index));
            }
        }
        Ok(())
    }

    pub(in crate::hir::thir) fn default_empty_vectors(
        &self,
        values: &[ArgumentType],
        order: &[usize],
        types: &mut [Option<GenericArgument>],
    ) {
        // Empty literals contribute only their minimum number of Vec layers.
        // Merge all of those bounds before applying the default element type.
        if types.iter().all(Option::is_some) {
            return;
        }
        let mut depths: Vec<Option<usize>> = vec![None; types.len()];
        for (&i, value) in order.iter().zip(values) {
            let pattern = &self.parameters[i].0;
            if let Pattern::Parameter { index, layers } = pattern
                && types[*index].is_none()
            {
                let required = value.ty.vector_depth().saturating_sub(layers.len());
                depths[*index] = Some(required.max(depths[*index].unwrap_or(0)));
            }
        }
        for (ty, depth) in types.iter_mut().zip(depths) {
            if let Some(depth) = depth {
                *ty = Some(GenericArgument::Type(
                    (0..depth).fold(Type::Int, |t, _| Type::vector_of(t)),
                ));
            }
        }
    }
}
