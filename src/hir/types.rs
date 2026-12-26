use std::{fmt, rc::Rc};

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct EnumType {
    pub(crate) name: String,
    pub(crate) declaration: crate::source::Position,
    pub(crate) variants: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) struct RecordType {
    pub(crate) is_closure: bool,
    pub(crate) access: crate::types::RecordAccess,
    pub(crate) id: usize,
    pub(crate) name: String,
    pub(crate) position: crate::source::Position,
    pub(crate) parameter_kinds: Vec<Option<ConstantKind>>,
    pub(crate) variants: Vec<(String, usize)>,
}

impl RecordType {
    pub(super) fn hook(
        &self,
        sources: &crate::source::SourceFiles,
    ) -> Option<crate::hooks::RecordHook> {
        crate::hooks::record(&self.name, self.position, sources)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ConstantKind {
    Int,
    Bool,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Constant {
    Symbol(Rc<super::thir::Symbol>, ConstantKind),
    Int(i64),
    Bool(bool),
}

impl Constant {
    pub(crate) fn kind(&self) -> ConstantKind {
        match self {
            Self::Symbol(_, kind) => *kind,
            Self::Int(_) => ConstantKind::Int,
            Self::Bool(_) => ConstantKind::Bool,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum GenericArgument {
    Type(Type),
    Constant(Constant),
}

impl GenericArgument {
    pub(crate) fn constant_kind(&self) -> Option<ConstantKind> {
        match self {
            Self::Type(_) => None,
            Self::Constant(value) => Some(value.kind()),
        }
    }

    pub(crate) fn ty(&self) -> Option<&Type> {
        if let Self::Type(ty) = self {
            Some(ty)
        } else {
            None
        }
    }
}

impl fmt::Debug for GenericArgument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Type(ty) => ty.fmt(f),
            Self::Constant(Constant::Int(n)) => n.fmt(f),
            Self::Constant(Constant::Bool(b)) => b.fmt(f),
            Self::Constant(Constant::Symbol(s, _)) => f.write_str(&s.name),
        }
    }
}

#[derive(PartialEq, Eq, Hash, Clone)]
pub(crate) struct FunctionFamily {
    pub(crate) name: String,
    pub(crate) declaration: usize,
    pub(crate) arguments: Vec<GenericArgument>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum Type {
    Rigid(Rc<super::thir::Symbol>),
    Unit,
    Function(Rc<FunctionFamily>),
    Tuple(Rc<[Type]>),
    Enum(Rc<EnumType>),
    Record {
        definition: Rc<RecordType>,
        arguments: Rc<[GenericArgument]>,
    },
    Int,
    Int128,
    Float,
    Char,
    Bool,
    Str,
    Vector(Rc<Type>),
    Option(Rc<Type>),
}

impl Type {
    pub(crate) fn vector_of(element: Self) -> Self {
        Self::Vector(Rc::new(element))
    }
    pub(crate) fn option_of(element: Self) -> Self {
        Self::Option(Rc::new(element))
    }

    // Bound structural work before interning a specialization. Repeated parameters
    // can double the expanded argument size at each level.
    pub(crate) fn within_specialization_limit(&self) -> bool {
        let mut pending = vec![self];
        for _ in 0..16_384 {
            match pending.pop() {
                None => return true,
                Some(Self::Record { arguments, .. }) => {
                    pending.extend(arguments.iter().filter_map(GenericArgument::ty))
                }
                Some(Self::Function(family)) => {
                    pending.extend(family.arguments.iter().filter_map(GenericArgument::ty));
                }
                Some(Self::Tuple(arguments)) => pending.extend(arguments.iter()),
                Some(Self::Vector(t) | Self::Option(t)) => pending.push(t),
                _ => {}
            }
        }
        pending.is_empty()
    }

    pub(crate) fn vector_depth(&self) -> usize {
        match self {
            Self::Vector(child) => 1 + child.vector_depth(),
            _ => 0,
        }
    }
    pub(crate) fn is_vector(&self) -> bool {
        matches!(self, Self::Vector(_))
    }
    pub(crate) fn sequence_element(&self) -> Option<Self> {
        match self {
            Self::Str => Some(Self::Char),
            Self::Vector(child) => Some(child.as_ref().clone()),
            _ => None,
        }
    }
    pub(crate) fn supports_order(&self, ordering: &Type) -> bool {
        match self {
            Self::Unit
            | Self::Rigid(_)
            | Self::Function(_)
            | Self::Tuple(_)
            | Self::Record { .. }
            | Self::Option(_) => false,
            Self::Enum(_) => self == ordering,
            Self::Vector(child) => child.supports_order(ordering),
            _ => true,
        }
    }
    pub(crate) fn has_builtin_writer(&self) -> bool {
        match self {
            Self::Unit
            | Self::Rigid(_)
            | Self::Int128
            | Self::Float
            | Self::Function(_)
            | Self::Tuple(_)
            | Self::Record { .. }
            | Self::Option(_)
            | Self::Enum(_) => false,
            Self::Vector(t) => t.has_builtin_writer(),
            _ => true,
        }
    }
    pub(crate) fn input_element(&self) -> Option<&Self> {
        match self {
            Self::Vector(item) => item.input_element(),
            item => Some(item),
        }
    }
    pub(crate) fn input_depth(&self) -> usize {
        match self {
            Self::Vector(t) => 1 + t.input_depth(),
            _ => 0,
        }
    }
    pub(crate) fn option_element(&self) -> Option<Self> {
        match self {
            Self::Option(child) => Some(child.as_ref().clone()),
            _ => None,
        }
    }
}

impl fmt::Debug for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unit => f.write_str("Unit"),
            Self::Rigid(symbol) => f.write_str(&symbol.name),
            Self::Function(family) => {
                write!(f, "function '{}'", family.name)?;
                if !family.arguments.is_empty() {
                    write!(f, " {:?}", family.arguments)?;
                }
                Ok(())
            }
            Self::Vector(t) => write!(f, "Vec<{t:?}>"),
            Self::Option(t) => write!(f, "Option<{t:?}>"),
            Self::Tuple(items) => {
                f.write_str("(")?;
                for (i, t) in items.iter().enumerate() {
                    if i != 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{t:?}")?;
                }
                f.write_str(")")
            }
            Self::Record {
                definition,
                arguments,
            } => {
                f.write_str(&definition.name)?;
                if !arguments.is_empty() {
                    f.write_str("<")?;
                    for (i, ty) in arguments.iter().enumerate() {
                        if i != 0 {
                            f.write_str(", ")?;
                        }
                        write!(f, "{ty:?}")?;
                    }
                    f.write_str(">")?;
                }
                Ok(())
            }
            Self::Enum(kind) => f.write_str(&kind.name),
            Self::Int => f.write_str("Int"),
            Self::Int128 => f.write_str("Int128"),
            Self::Float => f.write_str("Float"),
            Self::Char => f.write_str("Char"),
            Self::Bool => f.write_str("Bool"),
            Self::Str => f.write_str("Str"),
        }
    }
}
