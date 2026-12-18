//! Generic function declarations, argument ordering and call-site inference.
use super::{
    ConstantKind, GenericArgument, Layer, Pattern, SourceFiles, Type, TypeBindings, ast, error,
    parameter_kind,
};
use crate::hir::Value;
use std::collections::HashSet;

pub(in crate::hir::lower) struct ArgumentType {
    pub(in crate::hir::lower) ty: Type,
    inferable_depth: Option<usize>,
}

impl ArgumentType {
    pub(in crate::hir::lower) fn known(ty: Type) -> Self {
        Self {
            ty,
            inferable_depth: None,
        }
    }

    pub(in crate::hir::lower) fn from_value(value: &Value, locals: &[Type]) -> Self {
        Self {
            ty: value.ty(locals),
            inferable_depth: value
                .needs_vector_type()
                .then(|| value.minimum_vector_depth()),
        }
    }
}

pub(in crate::hir::lower) enum ArgumentShapeError {
    Arity,
    Unknown(usize),
    Missing(usize),
}

pub(in crate::hir::lower) struct Declaration<'ast> {
    pub(in crate::hir::lower) function: &'ast ast::Function,
    pub(in crate::hir::lower) index: usize,
    pub(in crate::hir::lower) parameters: Vec<(Pattern, bool)>,
    pub(in crate::hir::lower) result: Option<Pattern>,
    pub(in crate::hir::lower) rank: usize,
    kinds: Vec<Option<ConstantKind>>,
}

impl<'ast> Declaration<'ast> {
    pub(in crate::hir::lower) fn parse(
        function: &'ast ast::Function,
        index: usize,
        aliases: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Self, String> {
        let mut names = HashSet::new();
        let mut kinds = Vec::new();
        for param in &function.type_parameters {
            kinds.push(parameter_kind(param, sources)?);
            if !names.insert(&param.name.text) {
                return Err(error(
                    sources,
                    &param.name,
                    format!("duplicate type parameter '{}'", param.name.text),
                ));
            }
        }
        names.clear();
        for param in &function.parameters {
            if function
                .type_parameters
                .iter()
                .any(|p| p.kind.is_some() && p.name.text == param.name.text)
            {
                return Err(error(
                    sources,
                    &param.name,
                    "parameter conflicts with a constant parameter",
                ));
            }
            if !names.insert(&param.name.text) {
                return Err(error(
                    sources,
                    &param.name,
                    format!("duplicate variable '{}'", param.name.text),
                ));
            }
        }
        let parse =
            |ty: &ast::TypeName| Pattern::parse(ty, &function.type_parameters, aliases, sources);
        let parameters = function
            .parameters
            .iter()
            .map(|p| Ok((parse(&p.ty)?, p.by_ref)))
            .collect::<Result<Vec<_>, String>>()?;
        let result = function.result.as_ref().map(parse).transpose()?;
        let rank = parameters
            .iter()
            .filter(|(p, _)| !matches!(p, Pattern::Concrete(_)))
            .count();
        Ok(Self {
            function,
            index,
            rank,
            kinds,
            parameters,
            result,
        })
    }

    pub(in crate::hir::lower) fn argument_order(
        &self,
        count: usize,
        keywords: &[ast::Lexeme],
    ) -> Result<Vec<usize>, ArgumentShapeError> {
        let params = &self.function.parameters;
        let positional = params.iter().take_while(|p| !p.named).count();
        if count.checked_sub(keywords.len()) != Some(positional) {
            return Err(ArgumentShapeError::Arity);
        }
        let mut order: Vec<_> = (0..positional).collect();
        for (i, keyword) in keywords.iter().enumerate() {
            let index = params[positional..]
                .iter()
                .position(|param| param.name.text == keyword.text)
                .ok_or(ArgumentShapeError::Unknown(i))?;
            order.push(positional + index);
        }
        for (i, p) in params.iter().enumerate().skip(positional) {
            if p.default.is_none() && !order[positional..].contains(&i) {
                return Err(ArgumentShapeError::Missing(i));
            }
        }
        Ok(order)
    }

    pub(in crate::hir::lower) fn returns_option(&self) -> bool {
        match &self.result {
            Some(Pattern::Concrete(ty)) => ty.option_element().is_some(),
            Some(Pattern::Parameter { layers, .. } | Pattern::Aggregate { layers, .. }) => {
                matches!(layers.first(), Some(Layer::Option))
            }
            None => false,
        }
    }

    pub(in crate::hir::lower) fn concrete(&self) -> bool {
        self.function.type_parameters.is_empty()
    }

    pub(in crate::hir::lower) fn accepts_explicit(&self, explicit: &[GenericArgument]) -> bool {
        self.kinds.len() == explicit.len()
            && self
                .kinds
                .iter()
                .zip(explicit)
                .all(|(kind, arg)| *kind == arg.constant_kind())
    }
    fn initial_types(&self, explicit: &[GenericArgument]) -> Option<Vec<Option<GenericArgument>>> {
        let count = self.function.type_parameters.len();
        if explicit.is_empty() {
            Some(vec![None; count])
        } else if self.accepts_explicit(explicit) {
            Some(explicit.iter().cloned().map(Some).collect())
        } else {
            None
        }
    }

    fn result_directed(&self) -> bool {
        matches!(
            self.function.name.text.as_str(),
            "__read__" | "__unwrap__" | "__coalesce_value__" | "__coalesce_test__"
        )
    }

    pub(in crate::hir::lower) fn argument_hints(
        &self,
        known: &[Option<Type>],
        keywords: &[ast::Lexeme],
        explicit: &[GenericArgument],
        expected: Option<Type>,
    ) -> Option<Vec<Option<Type>>> {
        let order = self.argument_order(known.len(), keywords).ok()?;
        let mut types = self.initial_types(explicit)?;
        let result_directed = self.result_directed();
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

    pub(in crate::hir::lower) fn infer(
        &self,
        values: &[ArgumentType],
        order: &[usize],
        explicit: &[GenericArgument],
        expected: Option<Type>,
    ) -> Option<Vec<GenericArgument>> {
        self.infer_with_bindings(values, order, self.initial_types(explicit)?, expected)
    }

    pub(in crate::hir::lower) fn infer_with_bindings(
        &self,
        values: &[ArgumentType],
        order: &[usize],
        mut types: Vec<Option<GenericArgument>>,
        expected: Option<Type>,
    ) -> Option<Vec<GenericArgument>> {
        debug_assert_eq!(types.len(), self.function.type_parameters.len());
        debug_assert_eq!(values.len(), order.len());
        for (&i, value) in order.iter().zip(values) {
            let pattern = &self.parameters[i].0;
            if value.inferable_depth.is_none() && !pattern.infer(value.ty.clone(), &mut types) {
                return None;
            }
        }
        // Result context fills missing parameters. Once the arguments determine
        // a specialization, its return type must not break an overload tie.
        if let (Some(pattern), Some(expected)) = (self.result.as_ref(), expected)
            && (self.result_directed() || types.iter().any(Option::is_none))
            && !pattern.infer(expected, &mut types)
        {
            return None;
        }
        // Empty literals contribute only their minimum number of Vec layers.
        // Merge all of those bounds before applying the default element type.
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
        for (&i, value) in order.iter().zip(values) {
            let pattern = &self.parameters[i].0;
            let ty = pattern.substitute(&types)?;
            if ty != value.ty
                && !value
                    .inferable_depth
                    .is_some_and(|min| ty.vector_depth() >= min)
            {
                return None;
            }
        }
        types.into_iter().collect()
    }
}
