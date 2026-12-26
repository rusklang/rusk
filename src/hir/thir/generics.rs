//! Resolve source type names into patterns. Binding and substitution operate on patterns only.
mod binding;
mod declaration;
mod inference;
pub(super) use declaration::{ArgumentShapeError, Declaration};

pub(super) use inference::{ArgumentType, InferenceFailure};

use super::error;
use crate::hir::types::{Constant, ConstantKind, GenericArgument};
use crate::{
    hir::{Type, types::RecordType},
    source::SourceFiles,
    syntax::ast,
};
use std::{collections::HashMap, rc::Rc};

/// A scope borrows the surrounding declarations. A pending alias shadows
/// its parent immediately, including during forward and cycle resolution.
#[derive(Default)]
pub(super) struct TypeBindings<'a> {
    parent: Option<&'a TypeBindings<'a>>,
    local: HashMap<&'a str, Option<TypeBinding>>,
}

impl<'a> TypeBindings<'a> {
    pub(super) fn child(&self) -> TypeBindings<'_> {
        TypeBindings {
            parent: if self.local.is_empty() {
                self.parent
            } else {
                Some(self)
            },
            local: HashMap::new(),
        }
    }

    pub(super) fn get(&self, name: &str) -> Option<&TypeBinding> {
        let mut scope = self;
        loop {
            if let Some(binding) = scope.local.get(name) {
                return binding.as_ref();
            }
            scope = scope.parent?;
        }
    }

    pub(super) fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub(super) fn reserve_alias(&mut self, name: &'a str) {
        self.local.insert(name, None);
    }

    pub(super) fn insert(&mut self, name: &'a str, binding: TypeBinding) {
        #[cfg(all(test, feature = "profile-hir"))]
        crate::compiler::profile::count_event(crate::compiler::profile::Metric::BindingsAdded, 1);
        self.local.insert(name, Some(binding));
    }
}

#[derive(Clone)]
pub(super) enum TypeBinding {
    Declared(Type),
    RecordTemplate(Rc<RecordType>),
    Parameter(Type),
    Constant(Constant),
}

impl TypeBinding {
    pub(super) fn ty(&self) -> Option<&Type> {
        match self {
            Self::Declared(ty) | Self::Parameter(ty) => Some(ty),
            Self::RecordTemplate(_) | Self::Constant(_) => None,
        }
    }

    pub(super) fn parameter(&self) -> Option<&Type> {
        match self {
            Self::Parameter(ty) => Some(ty),
            Self::Declared(_) | Self::RecordTemplate(_) | Self::Constant(_) => None,
        }
    }
}

pub(super) fn builtin_type(name: &str) -> Option<Type> {
    match name {
        "Unit" => Some(Type::Unit),
        "Int" => Some(Type::Int),
        "Int128" => Some(Type::Int128),
        "Float" => Some(Type::Float),
        "Char" => Some(Type::Char),
        "Bool" => Some(Type::Bool),
        "Str" => Some(Type::Str),
        _ => None,
    }
}

pub(super) fn resolve_type(
    ty: &ast::TypeName,
    bindings: &TypeBindings<'_>,
    sources: &SourceFiles,
) -> Result<Type, String> {
    let pattern = Pattern::parse(ty, &[], bindings, sources)?;
    Ok(pattern.substitute(&[]).expect("fully bound type"))
}

pub(super) fn resolve_argument(
    arg: &ast::TypeName,
    bindings: &TypeBindings<'_>,
    sources: &SourceFiles,
) -> Result<GenericArgument, String> {
    if let Some(n) = constant(arg, bindings, sources)? {
        return Ok(GenericArgument::Constant(n));
    }
    resolve_type(arg, bindings, sources).map(GenericArgument::Type)
}

pub(super) fn constant(
    arg: &ast::TypeName,
    bindings: &TypeBindings<'_>,
    sources: &SourceFiles,
) -> Result<Option<Constant>, String> {
    if !arg.arguments.is_empty() {
        return Ok(None);
    }
    if let Some(TypeBinding::Constant(n)) = bindings.get(arg.name.text.as_str()) {
        return Ok(Some(n.clone()));
    }
    if let Ok(b) = arg.name.text.parse::<bool>() {
        return Ok(Some(Constant::Bool(b)));
    }
    if arg
        .name
        .text
        .starts_with(|c: char| c.is_ascii_digit() || c == '-')
    {
        return arg
            .name
            .text
            .parse()
            .map(|n| Some(Constant::Int(n)))
            .map_err(|_| error(sources, &arg.name, "integer argument is out of range"));
    }
    Ok(None)
}

pub(super) fn parameter_kinds(
    parameters: &[ast::GenericParameter],
    sources: &SourceFiles,
) -> Result<Vec<Option<ConstantKind>>, String> {
    let mut seen = std::collections::HashSet::new();
    let mut kinds = Vec::with_capacity(parameters.len());
    for param in parameters {
        kinds.push(parameter_kind(param, sources)?);
        if !seen.insert(&param.name.text) {
            return Err(error(
                sources,
                &param.name,
                format!("duplicate type parameter '{}'", param.name.text),
            ));
        }
    }
    Ok(kinds)
}

fn parameter_kind(
    param: &ast::GenericParameter,
    sources: &SourceFiles,
) -> Result<Option<ConstantKind>, String> {
    if param.name.text.starts_with("__RuskConcreteType_") {
        return Err(error(
            sources,
            &param.name,
            "reserved internal type parameter name",
        ));
    }
    match &param.kind {
        None => Ok(None),
        Some(kind) => match kind.text.as_str() {
            "Int" => Ok(Some(ConstantKind::Int)),
            "Bool" => Ok(Some(ConstantKind::Bool)),
            _ => Err(error(
                sources,
                kind,
                "constant parameter requires Int or Bool",
            )),
        },
    }
}

#[derive(Clone)]
pub(in crate::hir) enum ArgumentPattern {
    Type(Pattern),
    Constant(Constant),
    Projected(Rc<super::contracts::Projection>),
    Parameter(usize),
}

fn require_tuple(ty: &ast::TypeName, sources: &SourceFiles) -> Result<(), String> {
    if ty.arguments.len() < 2 {
        return Err(error(
            sources,
            &ty.name,
            "Tuple requires at least two element types",
        ));
    }
    Ok(())
}

fn unary_layer(ty: &ast::TypeName, sources: &SourceFiles) -> Result<Layer, String> {
    let layer = Layer::of(&ty.name, sources)?;
    if ty.arguments.len() != 1 {
        return Err(error(
            sources,
            &ty.name,
            format!("{} expects one type argument", ty.name.text),
        ));
    }
    Ok(layer)
}

#[derive(Clone, Copy)]
pub(in crate::hir) enum Layer {
    Vector,
    Option,
}

impl Layer {
    fn of(name: &ast::Lexeme, sources: &SourceFiles) -> Result<Self, String> {
        match name.text.as_str() {
            "Option" => Ok(Self::Option),
            "Vec" => Ok(Self::Vector),
            _ => Err(error(
                sources,
                name,
                format!("type '{}' does not take type arguments", name.text),
            )),
        }
    }
    fn wrap_all(layers: &[Self], base: Type) -> Type {
        layers.iter().rev().fold(base, |ty, layer| layer.wrap(ty))
    }

    fn wrap(self, inner: Type) -> Type {
        match self {
            Self::Vector => Type::vector_of(inner),
            Self::Option => Type::option_of(inner),
        }
    }
    fn inner(self, ty: Type) -> Option<Type> {
        match self {
            Self::Vector if ty.is_vector() => ty.sequence_element(),
            Self::Option => ty.option_element(),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(in crate::hir) enum Pattern {
    Concrete(Type),
    Projected {
        projection: Rc<super::contracts::Projection>,
        layers: Vec<Layer>,
    },
    Parameter {
        index: usize,
        layers: Vec<Layer>,
    },
    Aggregate {
        record: Option<Rc<RecordType>>,
        fields: Vec<ArgumentPattern>,
        layers: Vec<Layer>,
    },
}

impl Pattern {
    pub(super) fn tuple(fields: Vec<Self>) -> Self {
        Self::Aggregate {
            record: None,
            fields: fields.into_iter().map(ArgumentPattern::Type).collect(),
            layers: Vec::new(),
        }
    }

    pub(super) fn optional(mut self) -> Self {
        match &mut self {
            Self::Concrete(ty) => return Self::Concrete(Type::option_of(ty.clone())),
            Self::Projected { layers, .. }
            | Self::Parameter { layers, .. }
            | Self::Aggregate { layers, .. } => layers.insert(0, Layer::Option),
        }
        self
    }

    pub(super) fn parse(
        ty: &ast::TypeName,
        params: &[ast::GenericParameter],
        aliases: &TypeBindings<'_>,
        sources: &SourceFiles,
    ) -> Result<Self, String> {
        Self::parse_with(ty, params, aliases, sources, None)
    }

    pub(super) fn parse_with(
        mut ty: &ast::TypeName,
        params: &[ast::GenericParameter],
        aliases: &TypeBindings<'_>,
        sources: &SourceFiles,
        projections: Option<&super::contracts::Projections>,
    ) -> Result<Self, String> {
        let mut layers = Vec::new();
        while matches!(ty.name.text.as_str(), "Vec" | "Option")
            && let Some(inner) = ty.arguments.first()
        {
            layers.push(unary_layer(ty, sources)?);
            ty = inner;
        }
        if let Some(projections) = projections
            && ty.name.text.contains("::")
        {
            let projection = match projections.get(&ty.name.text) {
                Some(Some(p)) => p.clone(),
                Some(None) => {
                    return Err(error(
                        sources,
                        &ty.name,
                        format!("ambiguous associated type '{}'", ty.name.text),
                    ));
                }
                None => {
                    return Err(error(
                        sources,
                        &ty.name,
                        format!("no bound declares associated type '{}'", ty.name.text),
                    ));
                }
            };
            if !ty.arguments.is_empty() {
                return Err(error(
                    sources,
                    &ty.name,
                    "associated type does not take type arguments",
                ));
            }
            if projection.constant.is_some() {
                return Err(error(
                    sources,
                    &ty.name,
                    "expected a type, found an associated constant",
                ));
            }
            return Ok(Self::Projected { projection, layers });
        }
        if let Some(index) = params.iter().position(|p| p.name.text == ty.name.text) {
            if params[index].kind.is_some() {
                return Err(error(
                    sources,
                    &ty.name,
                    "expected a type, found a constant parameter",
                ));
            }
            if !ty.arguments.is_empty() {
                return Err(error(
                    sources,
                    &ty.name,
                    "type parameter does not take type arguments",
                ));
            }
            return Ok(Self::Parameter { index, layers });
        }
        let record = match aliases.get(ty.name.text.as_str()) {
            Some(TypeBinding::RecordTemplate(def)) => Some(def.clone()),
            _ => None,
        };
        if let Some(def) = &record {
            if ty.arguments.len() != def.parameter_kinds.len() {
                return Err(error(
                    sources,
                    &ty.name,
                    format!(
                        "type '{}' expects {} type arguments",
                        def.name,
                        def.parameter_kinds.len()
                    ),
                ));
            }
        } else if ty.name.text == "Tuple" {
            require_tuple(ty, sources)?;
        } else if !ty.arguments.is_empty() {
            return Err(error(
                sources,
                &ty.name,
                format!("type '{}' does not take type arguments", ty.name.text),
            ));
        }
        if record.is_some() || ty.name.text == "Tuple" {
            let fields = ty
                .arguments
                .iter()
                .enumerate()
                .map(|(index, t)| {
                    if let Some(kind) = record.as_ref().and_then(|r| r.parameter_kinds[index]) {
                        if let Some(Some(projection)) =
                            projections.and_then(|p| p.get(&t.name.text))
                            && projection.constant == Some(kind)
                            && t.arguments.is_empty()
                        {
                            return Ok(ArgumentPattern::Projected(projection.clone()));
                        }
                        if let Some(i) = params.iter().position(|p| p.name.text == t.name.text) {
                            if parameter_kind(&params[i], sources)? == Some(kind)
                                && t.arguments.is_empty()
                            {
                                return Ok(ArgumentPattern::Parameter(i));
                            }
                        } else if let Some(value) = constant(t, aliases, sources)?
                            && value.kind() == kind
                        {
                            return Ok(ArgumentPattern::Constant(value));
                        }
                        return Err(error(
                            sources,
                            &t.name,
                            match kind {
                                ConstantKind::Int => "expected an integer constant argument",
                                ConstantKind::Bool => "expected a boolean constant argument",
                            },
                        ));
                    }
                    Self::parse_with(t, params, aliases, sources, projections)
                        .map(ArgumentPattern::Type)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let aggregate = Self::Aggregate {
                record,
                fields,
                layers,
            };
            return Ok(aggregate
                .substitute(&vec![None; params.len()])
                .map_or(aggregate, Self::Concrete));
        }
        let base = aliases
            .get(ty.name.text.as_str())
            .and_then(TypeBinding::ty)
            .cloned()
            .or_else(|| builtin_type(&ty.name.text))
            .ok_or_else(|| {
                error(
                    sources,
                    &ty.name,
                    format!("unknown type '{}'", ty.name.text),
                )
            })?;
        Ok(Self::Concrete(Layer::wrap_all(&layers, base)))
    }
}
