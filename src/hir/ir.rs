use crate::source::Position;
pub(crate) use crate::syntax::ast::{ComparisonOp, OutputMode};
use crate::types::BitCount;

pub(crate) struct Program {
    pub(super) records: Vec<super::thir::RecordFields>,
    pub(crate) interactive: bool,
    pub(crate) locals: Vec<Type>,
    pub(crate) statements: Vec<Statement>,
    pub(crate) functions: Vec<Function>,
}

#[derive(Clone)]
pub(crate) struct Function {
    pub(crate) track_caller: bool,
    pub(crate) locals: Vec<Type>,
    pub(crate) ref_parameters: Vec<bool>,
    pub(crate) result: Option<Type>,
    pub(crate) statements: Vec<Statement>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct FunctionId(pub(crate) usize);

pub(crate) use super::types::Type;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct LocalId(pub(crate) usize);

#[derive(Clone)]
pub(crate) struct Match<T> {
    pub(crate) subject: Box<Value>,
    pub(crate) arms: Vec<MatchArm<T>>,
}

// Every arm is checked, including ones a literal subject or guard rules
// out. Only reachable exits can affect return inference and emitted code.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArmReach {
    Never,
    GuardOnly,
    Body,
}

impl<T> Match<T> {
    pub(crate) fn reachable(&self) -> impl Iterator<Item = &MatchArm<T>> {
        self.arms.iter().filter(|arm| arm.reach != ArmReach::Never)
    }
}

#[derive(Clone)]
pub(crate) struct MatchArm<T> {
    pub(crate) reach: ArmReach,
    pub(crate) pattern: Pattern,
    pub(crate) guard: Option<Value>,
    pub(crate) body: T,
}

#[derive(Clone, Copy)]
pub(crate) enum Relation {
    Native(ComparisonOp),
    Hook {
        position: Position,
        function: FunctionId,
        op: ComparisonOp,
    },
}

#[derive(Clone)]
pub(crate) struct OutputValue {
    pub(crate) value: Value,
    pub(crate) writer: Option<(FunctionId, bool, Position)>,
}

#[derive(Clone)]
pub(crate) enum Projection {
    Index(Position, Value),
    PendingField(FunctionId),
    Field { index: usize, ty: Type },
}

#[derive(Clone)]
pub(crate) struct SequenceTarget {
    pub(crate) root: LocalId,
    pub(crate) path: Vec<Projection>,
    pub(crate) ty: Type,
}

#[derive(Clone)]
pub(crate) enum Reader {
    Token,
    Float(FunctionId),
    Function { id: FunctionId, dimensions: usize },
    Tuple(Vec<(Type, Reader)>),
}

#[derive(Clone, Copy)]
pub(crate) enum IndexUpdate {
    Builtin(IntegerOp, Position),
    // Save the element before evaluating an overloaded operator and its RHS.
    Capture(LocalId),
    // Update a native subobject through its index methods, then store it back.
    Nested(LocalId),
}

// Keep a delayed index operation together until its receiver is known.
// A native path must use the current root, whereas an Index/IndexSet
// implementation can have observable read and write effects.
#[derive(Clone)]
pub(crate) struct IndexRead {
    pub(super) getter: Call,
    pub(super) key: LocalId,
    pub(super) old: LocalId,
    pub(super) result: Type,
}

#[derive(Clone)]
pub(crate) struct IndexedWrite {
    pub(super) result: Option<LocalId>,
    pub(super) vector: LocalId,
    pub(super) read: Option<IndexRead>,
    pub(super) inner: Vec<Statement>,
    pub(super) setter: Call,
}

#[derive(Clone)]
pub(crate) enum Statement {
    PendingIndex(Box<IndexedWrite>),
    Uninitialized {
        local: LocalId,
        name: String,
        position: Position,
    },
    Match(Match<Vec<Statement>>),
    Assign {
        destination: LocalId,
        value: Value,
    },
    Update {
        destination: LocalId,
        op: IntegerOp,
        position: Position,
        value: Value,
    },
    SetIndex {
        position: Position,
        result: Option<LocalId>,
        vector: LocalId,
        indices: Vec<Projection>,
        compound: Option<IndexUpdate>,
        value: Value,
    },
    Write(Vec<OutputValue>, OutputMode),
    // A source position marks a return that participates in lambda inference.
    Return(Option<Value>, Option<Position>),
    Call(Call),
    Discard(Value),
    Assert(Value, Position, String),
    Push {
        vector: SequenceTarget,
        value: Value,
        position: Position,
    },
    ReadScalar {
        reader: Reader,
        destination: LocalId,
        position: Position,
    },
    ReadVector {
        reader: Reader,
        destination: LocalId,
        lengths: Vec<Value>,
        position: Position,
    },
    While {
        test_after_body: bool,
        condition: Value,
        body: Vec<Statement>,
        else_block: Vec<Statement>,
    },
    For {
        destination: LocalId,
        source: ForSource,
        body: Vec<Statement>,
        else_block: Vec<Statement>,
    },
    // Number of intervening loop bodies between the jump and its destination.
    Break(usize),
    Continue(usize),
    If {
        condition: Value,
        then_block: Vec<Statement>,
        else_block: Vec<Statement>,
    },
}

#[derive(Clone)]
pub(crate) enum ForSource {
    Range {
        start: Value,
        end: Value,
        step: Option<(Box<Value>, Position)>,
        reverse: bool,
    },
    Sequence(Value),
    Cursor(Box<Cursor>),
}

/// Preserve the iteration decision until the source type is concrete.
/// An explicit call to into_iter is a different operation.
#[derive(Clone)]
pub(crate) struct Cursor {
    pub(super) owner: Type,
    pub(crate) local: LocalId,
    pub(crate) initial: Value,
    pub(crate) condition: Value,
    pub(crate) next: Value,
}

#[derive(Clone)]
pub(crate) struct Call {
    pub(crate) position: Position,
    pub(crate) receiver: Option<Box<Value>>,
    pub(crate) function: FunctionId,
    pub(crate) arguments: Vec<Argument>,
}

#[derive(Clone)]
pub(crate) enum Argument {
    Value(Value),
    Ref(LocalId),
    FieldRef {
        root: LocalId,
        index: usize,
        ty: Type,
    },
}

#[derive(Clone)]
pub(crate) enum Pattern {
    Variant {
        index: usize,
        element: Type,
        inner: Box<Pattern>,
    },
    Fields(Vec<(Type, Pattern)>),
    Or(Vec<Pattern>),
    Bind(LocalId),
    Wildcard,
    Literal(Box<Value>),
    Some(Box<Pattern>),
    None,
}

#[derive(Clone)]
pub(crate) enum Value {
    Constant(super::types::Constant),
    Unit,
    // A block that transfers control can occupy any expression position.
    Unreachable(Type),
    Block {
        statements: Vec<Statement>,
        tail: Box<Value>,
    },
    Function(std::rc::Rc<super::types::FunctionFamily>),
    Match {
        branches: Match<Value>,
        result: Type,
    },
    Optional {
        element: Type,
        value: Option<Box<Value>>,
        position: Position,
    },
    Unwrap {
        element: Type,
        option: Box<Value>,
        position: Position,
    },
    WithLocal {
        local: LocalId,
        value: Box<Value>,
        body: Box<Value>,
    },
    Matches {
        subject: Box<Value>,
        pattern: Pattern,
    },
    TryRead {
        reader: Reader,
        element: Type,
        position: Position,
    },
    ReadLine(Position),
    Record {
        ty: Type,
        fields: Vec<(usize, Value)>,
    },
    Field {
        receiver: Box<Value>,
        index: usize,
        ty: Type,
    },
    Variant {
        kind: std::rc::Rc<super::types::EnumType>,
        index: usize,
    },
    Int(i64),
    Int128(i128),
    Float(f64),
    Str {
        bytes: Vec<u8>,
        position: Position,
    },
    Char(u8),
    Bool(bool),
    Local(LocalId, Option<Position>),
    Vector {
        inferable: bool,
        ty: Type,
        position: Position,
        elements: Vec<Value>,
    },
    RepeatVector {
        ty: Type,
        position: Position,
        value: Box<Value>,
        length: Box<Value>,
    },
    Index {
        position: Position,
        vector: Box<Value>,
        index: Box<Value>,
        element: Type,
    },
    Length(Box<Value>),
    // The actual access, not normalization, reports a bounds error.
    NormalizedIndex {
        index: Box<Value>,
        length: Box<Value>,
    },
    CountBits(BitCount, Box<Value>),
    Overflowing {
        op: crate::types::CheckedOp,
        left: Box<Value>,
        right: Box<Value>,
        result: Type,
    },
    FloatBits {
        value: Box<Value>,
        result: Type,
    },
    Contains {
        sequence: Box<Value>,
        needle: Box<Value>,
    },
    Convert {
        value: Box<Value>,
        result: Type,
        position: Position,
    },
    Pop {
        vector: SequenceTarget,
        position: Position,
    },
    If {
        condition: Box<Value>,
        then_value: Box<Value>,
        else_value: Box<Value>,
        result: Type,
    },
    Call {
        call: Call,
        result: Type,
    },
    Binary {
        result: Type,
        op: IntegerOp,
        position: Position,
        left: Box<Value>,
        right: Box<Value>,
    },
    Compare {
        op: Relation,
        left: Box<Value>,
        right: Box<Value>,
        rest: Vec<(Relation, Value)>,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum IntegerOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,
    Power,
    Minimum,
    Maximum,
}

pub(super) struct BinaryContract {
    pub(super) symbol: &'static str,
    pub(super) binary: (&'static str, &'static str),
    pub(super) update: (&'static str, &'static str),
}

impl IntegerOp {
    pub(super) fn contract(self) -> BinaryContract {
        let (symbol, binary, update) = match self {
            Self::Add => ("+", ("Add", "add"), ("AddAssign", "add_assign")),
            Self::Subtract => ("-", ("Sub", "sub"), ("SubAssign", "sub_assign")),
            Self::Multiply => ("*", ("Mul", "mul"), ("MulAssign", "mul_assign")),
            Self::Divide => ("/", ("Div", "div"), ("DivAssign", "div_assign")),
            Self::Power => ("**", ("Pow", "pow"), ("PowAssign", "pow_assign")),
            Self::Remainder => ("%", ("Rem", "rem"), ("RemAssign", "rem_assign")),
            Self::ShiftLeft => ("<<", ("Shl", "shl"), ("ShlAssign", "shl_assign")),
            Self::ShiftRight => (">>", ("Shr", "shr"), ("ShrAssign", "shr_assign")),
            Self::BitAnd => ("&", ("BitAnd", "bitand"), ("BitAndAssign", "bitand_assign")),
            Self::BitOr => ("|", ("BitOr", "bitor"), ("BitOrAssign", "bitor_assign")),
            Self::BitXor => ("^", ("BitXor", "bitxor"), ("BitXorAssign", "bitxor_assign")),
            Self::Minimum => ("<?", ("Min", "min"), ("MinAssign", "min_assign")),
            Self::Maximum => (">?", ("Max", "max"), ("MaxAssign", "max_assign")),
        };
        BinaryContract {
            symbol,
            binary,
            update,
        }
    }

    pub(super) fn ordered_method(self, update: bool) -> Option<&'static str> {
        match (self, update) {
            (Self::Minimum, false) => Some("ordered_min"),
            (Self::Maximum, false) => Some("ordered_max"),
            (Self::Minimum, true) => Some("ordered_min_assign"),
            (Self::Maximum, true) => Some("ordered_max_assign"),
            _ => None,
        }
    }

    pub(super) fn updates(self, target: &Type, rhs: Type, ordering: &Type) -> bool {
        self.result(target.clone(), rhs, ordering).as_ref() == Some(target)
    }

    pub(super) fn result(self, left: Type, right: Type, ordering: &Type) -> Option<Type> {
        match (self, left, right) {
            (Self::Minimum | Self::Maximum, a, b) if a == b && a.supports_order(ordering) => {
                Some(a)
            }
            (Self::Add, a, b) if a == b && a.sequence_element().is_some() => Some(a),
            (
                Self::Add
                | Self::Subtract
                | Self::Multiply
                | Self::Divide
                | Self::Remainder
                | Self::BitAnd
                | Self::BitOr
                | Self::BitXor,
                Type::Int128,
                Type::Int128,
            ) => Some(Type::Int128),
            (Self::ShiftLeft | Self::ShiftRight | Self::Power, Type::Int128, Type::Int) => {
                Some(Type::Int128)
            }
            (
                Self::Add | Self::Subtract | Self::Multiply | Self::Divide | Self::Power,
                Type::Float,
                Type::Float,
            ) => Some(Type::Float),
            (_, Type::Int, Type::Int) => Some(Type::Int),
            (Self::Add | Self::Subtract, Type::Char, Type::Int) => Some(Type::Char),
            (Self::Subtract, Type::Char, Type::Char) => Some(Type::Int),
            _ => None,
        }
    }
}

impl Value {
    pub(super) fn after(statement: Statement) -> Self {
        Self::Block {
            statements: vec![statement],
            tail: Box::new(Self::Unit),
        }
    }

    // An unconstrained [] defaults to Vec<Int>. Branches and concatenation can
    // carry that default until a surrounding declaration or operand supplies a type.
    pub(super) fn needs_vector_type(&self) -> bool {
        match self {
            Self::Unreachable(_) => true,
            Self::Block { tail, .. } => tail.needs_vector_type(),
            Self::Vector {
                elements,
                inferable,
                ..
            } => *inferable && elements.iter().all(Self::needs_vector_type),
            Self::Match { branches, .. } => {
                branches.arms.iter().all(|arm| arm.body.needs_vector_type())
            }
            Self::RepeatVector { value, .. } => value.needs_vector_type(),
            Self::If {
                then_value,
                else_value,
                ..
            } => then_value.needs_vector_type() && else_value.needs_vector_type(),
            Self::Binary {
                op: IntegerOp::Add | IntegerOp::Minimum | IntegerOp::Maximum,
                left,
                right,
                ..
            } => left.needs_vector_type() && right.needs_vector_type(),
            _ => false,
        }
    }

    pub(super) fn accepts_vector_hint(&self, expected: Type) -> bool {
        self.needs_vector_type() && expected.vector_depth() >= self.minimum_vector_depth()
    }

    pub(super) fn infer_vector_type(&mut self, expected: Type) {
        if self.accepts_vector_hint(expected.clone()) {
            self.apply_vector_type(expected);
        }
    }

    // Empty literals may gain layers from context but each explicit pair of
    // brackets still requires its own Vec layer.
    pub(super) fn minimum_vector_depth(&self) -> usize {
        match self {
            Self::Block { tail, .. } => tail.minimum_vector_depth(),
            Self::Vector { elements, .. } => {
                1 + elements
                    .iter()
                    .map(Self::minimum_vector_depth)
                    .max()
                    .unwrap_or(0)
            }
            Self::Match { branches, .. } => branches
                .arms
                .iter()
                .map(|arm| arm.body.minimum_vector_depth())
                .max()
                .unwrap_or(0),
            Self::RepeatVector { value, .. } => 1 + value.minimum_vector_depth(),
            Self::If {
                then_value,
                else_value,
                ..
            }
            | Self::Binary {
                left: then_value,
                right: else_value,
                ..
            } => then_value
                .minimum_vector_depth()
                .max(else_value.minimum_vector_depth()),
            _ => 0,
        }
    }

    fn apply_vector_type(&mut self, expected: Type) {
        match self {
            Self::Unreachable(ty) => *ty = expected,
            Self::Block { tail, .. } => tail.apply_vector_type(expected),
            Self::Match { branches, result } => {
                *result = expected.clone();
                for arm in &mut branches.arms {
                    arm.body.apply_vector_type(expected.clone());
                }
            }
            Self::Vector { ty, elements, .. } => {
                *ty = expected.clone();
                for value in elements {
                    value.apply_vector_type(expected.sequence_element().unwrap());
                }
            }
            Self::RepeatVector { ty, value, .. } => {
                *ty = expected.clone();
                value.apply_vector_type(expected.sequence_element().unwrap());
            }
            Self::If {
                result,
                then_value,
                else_value,
                ..
            }
            | Self::Binary {
                result,
                left: then_value,
                right: else_value,
                ..
            } => {
                *result = expected.clone();
                then_value.apply_vector_type(expected.clone());
                else_value.apply_vector_type(expected);
            }
            _ => unreachable!("expected inferred vector"),
        }
    }

    pub(super) fn ty(&self, locals: &[Type]) -> Type {
        match self {
            Self::Block { tail, .. } => tail.ty(locals),
            Self::Constant(c) => match c.kind() {
                super::types::ConstantKind::Bool => Type::Bool,
                super::types::ConstantKind::Int => Type::Int,
            },
            Self::Unit => Type::Unit,
            Self::Unreachable(ty) => ty.clone(),
            Self::Binary { result, .. }
            | Self::Overflowing { result, .. }
            | Self::FloatBits { result, .. }
            | Self::Convert { result, .. } => result.clone(),
            Self::Optional { element, .. } | Self::TryRead { element, .. } => {
                Type::option_of(element.clone())
            }
            Self::Unwrap { element, .. } => element.clone(),
            Self::WithLocal { body, .. } => body.ty(locals),
            Self::Record { ty, .. } | Self::Field { ty, .. } => ty.clone(),
            Self::Function(family) => Type::Function(family.clone()),
            Self::Variant { kind, .. } => Type::Enum(kind.clone()),
            Self::Int128(_) => Type::Int128,
            Self::Float(_) => Type::Float,
            Self::Int(_)
            | Self::NormalizedIndex { .. }
            | Self::Length(_)
            | Self::CountBits(_, _) => Type::Int,
            Self::Pop { vector, .. } => vector
                .ty
                .sequence_element()
                .expect("pop target must be a vector"),
            Self::Vector { ty, .. } | Self::RepeatVector { ty, .. } => ty.clone(),
            Self::Char(_) => Type::Char,
            Self::ReadLine(_) | Self::Str { .. } => Type::Str,
            Self::Index { element, .. } => element.clone(),
            Self::Matches { .. } | Self::Bool(_) | Self::Compare { .. } | Self::Contains { .. } => {
                Type::Bool
            }
            Self::Local(LocalId(index), _) => locals[*index].clone(),
            Self::Call { result, .. } | Self::If { result, .. } | Self::Match { result, .. } => {
                result.clone()
            }
        }
    }
}

impl Function {
    // Each function's argument slots form a prefix. Borrowing analysis
    // and lowering both index that prefix without a signature lookup.
    pub(crate) fn validate_signature(&self, index: usize) {
        let _stage = crate::diagnostics::enter(crate::diagnostics::Stage::HirValidation);
        assert!(
            self.ref_parameters.len() <= self.locals.len(),
            "HIR invariant violated: function {index} has more parameters than locals"
        );
        assert!(
            self.result.is_none() || !super::flow(&self.statements).next,
            "HIR invariant violated: function {index} can fall through without a result"
        );
    }
}

impl Statement {
    pub(super) fn ret(value: Option<Value>) -> Self {
        Self::Return(value, None)
    }
}
