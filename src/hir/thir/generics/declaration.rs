//! Generic function declarations and call argument ordering.
use super::super::contracts::{Contracts, Requirement};
use super::{
    ConstantKind, GenericArgument, Layer, Pattern, SourceFiles, TypeBindings, ast, error,
    parameter_kinds,
};
use std::{collections::HashSet, rc::Rc};

pub(in crate::hir::thir) enum ArgumentShapeError {
    Arity,
    Unknown(usize),
    Missing(usize),
}

pub(in crate::hir::thir) struct Declaration<'ast> {
    pub(in crate::hir::thir) projections: super::super::contracts::Projections,
    pub(in crate::hir::thir) requirements: Rc<[Requirement]>,
    pub(in crate::hir::thir) function: &'ast ast::Function,
    pub(in crate::hir::thir) index: usize,
    pub(in crate::hir::thir) parameters: Vec<(Pattern, bool)>,
    pub(in crate::hir::thir) result: Option<Pattern>,
    pub(in crate::hir::thir) rank: usize,
    pub(in crate::hir::thir) kinds: Vec<Option<ConstantKind>>,
}

impl<'ast> Declaration<'ast> {
    pub(in crate::hir::thir) fn parse(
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
            requirements: requirements.into(),
            projections,
            function,
            index,
            rank,
            kinds,
            parameters,
            result,
        })
    }

    pub(in crate::hir::thir) fn argument_order(
        &self,
        count: usize,
        keywords: &[ast::Lexeme],
    ) -> Result<Vec<usize>, ArgumentShapeError> {
        argument_order(&self.function.parameters, count, keywords)
    }

    pub(in crate::hir::thir) fn returns_option(&self) -> bool {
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

    pub(in crate::hir::thir) fn concrete(&self) -> bool {
        self.function.type_parameters.is_empty()
    }

    pub(in crate::hir::thir) fn accepts_explicit(&self, explicit: &[GenericArgument]) -> bool {
        self.kinds.len() == explicit.len()
            && self
                .kinds
                .iter()
                .zip(explicit)
                .all(|(kind, arg)| *kind == arg.constant_kind())
    }
}

pub(in crate::hir::thir) fn argument_order(
    params: &[ast::TypedBinding],
    count: usize,
    keywords: &[ast::Lexeme],
) -> Result<Vec<usize>, ArgumentShapeError> {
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
