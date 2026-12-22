//! Generic function declarations and call argument ordering.
use super::super::contracts::{Contracts, Requirement};
use super::iteration::IterationConstraint;
use super::{
    ConstantKind, GenericArgument, Layer, Pattern, SourceFiles, TypeBindings, ast, error,
    parameter_kinds,
};
use std::{cell::OnceCell, collections::HashSet};

pub(in crate::hir::lower) enum ArgumentShapeError {
    Arity,
    Unknown(usize),
    Missing(usize),
}

pub(in crate::hir::lower) struct Declaration<'ast> {
    pub(in crate::hir::lower) projections: super::super::contracts::Projections,
    pub(in crate::hir::lower) requirements: Vec<Requirement<'ast>>,
    pub(in crate::hir::lower) function: &'ast ast::Function,
    pub(in crate::hir::lower) index: usize,
    pub(in crate::hir::lower) parameters: Vec<(Pattern, bool)>,
    pub(in crate::hir::lower) result: Option<Pattern>,
    pub(in crate::hir::lower) rank: usize,
    kinds: Vec<Option<ConstantKind>>,
    pub(super) iteration: OnceCell<Box<[IterationConstraint]>>,
}

impl<'ast> Declaration<'ast> {
    pub(in crate::hir::lower) fn parse(
        function: &'ast ast::Function,
        index: usize,
        aliases: &TypeBindings<'_>,
        contracts: &Contracts<'ast>,
        sources: &SourceFiles,
    ) -> Result<Self, String> {
        let kinds = parameter_kinds(&function.type_parameters, sources)?;
        let requirements = contracts.requirements(
            &function.type_parameters,
            &function.predicates,
            aliases,
            sources,
        )?;
        let mut names = HashSet::new();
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
        let projections = contracts.projections(&function.type_parameters, &requirements);
        let parse = |ty: &ast::TypeName| {
            Pattern::parse_with(
                ty,
                &function.type_parameters,
                aliases,
                sources,
                Some(&projections),
            )
        };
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
            requirements,
            projections,
            function,
            index,
            rank,
            kinds,
            iteration: OnceCell::new(),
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
            Some(
                Pattern::Projected { layers, .. }
                | Pattern::Parameter { layers, .. }
                | Pattern::Aggregate { layers, .. },
            ) => {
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
}
