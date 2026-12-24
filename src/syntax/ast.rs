mod depth;
mod lower;
mod traits;
pub(crate) use traits::*;

use crate::source::Position;

pub(crate) use lower::lower;

#[cfg_attr(test, derive(Debug))]
pub(crate) struct File {
    pub(crate) tuple_arities: std::collections::BTreeSet<usize>,
    pub(crate) interactive: Option<Position>,
    pub(crate) items: Vec<Item>,
}

#[cfg_attr(test, derive(Debug))]
pub(crate) enum Item {
    Include(Lexeme),
    Contract(Box<Contract>),
    Function(Function),
    Statement(Statement),
}

#[cfg_attr(test, derive(Debug))]
pub(crate) struct Program {
    pub(crate) contracts: Vec<Contract>,
    pub(crate) interactive: bool,
    pub(crate) library_types: Vec<TypeDeclaration>,
    pub(crate) type_declarations: Vec<TypeDeclaration>,
    pub(crate) statements: Vec<Statement>,
    pub(crate) functions: Vec<Function>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum FunctionOrigin {
    User,
    Library,
    LibraryPrivate,
    Intrinsic,
    Derived,
    DerivedHash,
    DerivedOrder,
    DerivedDefault,
}

impl FunctionOrigin {
    pub(crate) fn uses_user_types(self) -> bool {
        matches!(
            self,
            Self::User | Self::DerivedHash | Self::DerivedOrder | Self::DerivedDefault
        )
    }
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct GenericParameter {
    pub(crate) name: Lexeme,
    pub(crate) kind: Option<Lexeme>,
    pub(crate) bounds: Vec<TraitBound>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Function {
    pub(crate) predicates: Vec<Predicate>,
    pub(crate) origin: FunctionOrigin,
    pub(crate) name: Lexeme,
    pub(crate) type_parameters: Vec<GenericParameter>,
    pub(crate) parameters: Vec<TypedBinding>,
    pub(crate) result: Option<TypeName>,
    // Trait defaults can be instantiated by many impls. Only the signature
    // changes during substitution; the body is immutable.
    pub(crate) body: std::sync::Arc<[Statement]>,
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum OutputMode {
    Line,
    Raw,
    FlushLine,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum TypeDefinition {
    Alias(TypeName),
    Record {
        parameters: Vec<GenericParameter>,
        fields: Vec<(Lexeme, TypeName)>,
    },
    Enum {
        parameters: Vec<GenericParameter>,
        variants: Vec<(Lexeme, Vec<TypeName>)>,
    },
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct TypeDeclaration {
    pub(crate) derives: Vec<Lexeme>,
    pub(crate) access: crate::types::RecordAccess,
    pub(crate) name: Lexeme,
    pub(crate) definition: TypeDefinition,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Projection {
    Index(Position, Expression),
    Field(Lexeme),
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Assignment {
    pub(crate) name: Lexeme,
    pub(crate) indices: Vec<Projection>,
    pub(crate) compound: Option<(IntegerOp, Position)>,
    pub(crate) value: Expression,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Statement {
    Function(Box<Function>),
    Discard(Expression),
    TypeDeclaration(TypeDeclaration),
    Uninitialized {
        pattern: Pattern,
        annotation: Option<TypeName>,
    },
    Block(Vec<Statement>),
    Match(Match<Vec<Statement>>),
    Let {
        pattern: Pattern,
        failure: Option<(Position, Vec<Statement>)>,
        ty: Option<TypeName>,
        value: Expression,
    },
    Assign(Assignment),
    Write(Vec<Expression>, OutputMode),
    Read(Vec<InputBinding>),
    Return {
        keyword: Lexeme,
        value: Option<Expression>,
    },
    Call(Call),
    While {
        label: Option<Lexeme>,
        test_after_body: bool,
        condition: Condition,
        body: Vec<Statement>,
        else_block: Vec<Statement>,
    },
    For {
        label: Option<Lexeme>,
        binding: ForBinding,
        source: Box<ForSource>,
        body: Vec<Statement>,
        else_block: Vec<Statement>,
    },
    Break(Position, Option<Lexeme>),
    Continue(Position, Option<Lexeme>),
    If {
        condition: Condition,
        then_block: Vec<Statement>,
        else_block: Vec<Statement>,
    },
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Condition {
    Expression(Expression),
    Pattern {
        pattern: GuardedPattern,
        value: Expression,
    },
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Match<T> {
    pub(crate) position: Position,
    pub(crate) subject: Box<Expression>,
    pub(crate) arms: Vec<(GuardedPattern, T)>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct GuardedPattern {
    pub(crate) pattern: Pattern,
    pub(crate) guard: Option<Box<Expression>>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum PatternField {
    Field(Lexeme, Box<Pattern>),
    Rest(Position),
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Pattern {
    Tuple(Vec<Pattern>),
    Or(Vec<Pattern>),
    Named(Lexeme, Option<Vec<Pattern>>),
    Record {
        owner: TypeName,
        fields: Vec<PatternField>,
    },
    Variant {
        owner: TypeName,
        variant: Lexeme,
        payload: Vec<Pattern>,
    },
    Literal(Expression),
}

impl Pattern {
    pub(crate) fn position(&self) -> Position {
        match self {
            Self::Or(items) | Self::Tuple(items) => items[0].position(),
            Self::Named(name, _) => name.position,
            Self::Record { owner, .. } | Self::Variant { owner, .. } => owner.name.position,
            Self::Literal(value) => value.position(),
        }
    }
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum ForBinding {
    Name(Option<Lexeme>),
    Pattern(GuardedPattern),
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum ForSource {
    Sequence(Expression),
    Range {
        start: Expression,
        end: Expression,
        step: Option<Box<Expression>>,
        reverse: bool,
    },
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct TypedBinding {
    pub(crate) named: bool,
    pub(crate) default: Option<Expression>,
    // Defaults inherited from a trait use its original parameter names.
    pub(crate) default_names: Option<std::sync::Arc<[String]>>,
    pub(crate) by_ref: bool,
    pub(crate) name: Lexeme,
    pub(crate) ty: TypeName,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct InputBinding {
    pub(crate) keywords: Vec<Lexeme>,
    pub(crate) name: Lexeme,
    pub(crate) ty: Option<TypeName>,
    pub(crate) lengths: Vec<Expression>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct TypeName {
    pub(crate) name: Lexeme,
    pub(crate) arguments: Vec<TypeName>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Call {
    pub(crate) callee: Option<Box<Expression>>,
    pub(crate) keywords: Vec<Lexeme>,
    pub(crate) method: bool,
    pub(crate) name: Lexeme,
    pub(crate) type_arguments: Vec<TypeName>,
    pub(crate) arguments: Vec<Expression>,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum LambdaParameters {
    Typed(Vec<TypedBinding>),
    Inferred(Vec<Lexeme>),
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum Expression {
    Unit(Position),
    Assignment {
        position: Position,
        target: Box<Assignment>,
    },
    Block {
        position: Position,
        statements: Vec<Statement>,
        tail: Box<Expression>,
    },
    Lambda {
        position: Position,
        parameters: LambdaParameters,
        body: Box<Expression>,
    },
    Match(Match<Expression>),
    Tuple {
        position: Position,
        elements: Vec<Expression>,
    },
    Number(Lexeme),
    Char(Lexeme),
    Str(Lexeme),
    Bool {
        value: bool,
        position: Position,
    },
    Name(Lexeme),
    SpecializedFunction(Lexeme, Vec<TypeName>),
    Record {
        name: Lexeme,
        type_arguments: Vec<TypeName>,
        fields: Vec<(Lexeme, Expression)>,
    },
    Field {
        receiver: Box<Expression>,
        name: Lexeme,
    },
    Variant {
        owner: TypeName,
        variant: Lexeme,
        invocation: Option<Box<[Lexeme]>>,
        payload: Vec<Expression>,
    },
    Vector {
        position: Position,
        elements: Vec<Expression>,
    },
    RepeatVector {
        position: Position,
        value: Box<Expression>,
        length: Box<Expression>,
    },
    Index {
        position: Position,
        vector: Box<Expression>,
        index: Box<Expression>,
    },
    Call(Call),
    ThreeWay(Call),
    If {
        origin: IfOrigin,
        condition: Box<Condition>,
        then_value: Box<Expression>,
        else_value: Box<Expression>,
    },
    Coalesce {
        position: Position,
        option: Box<Expression>,
        fallback: Box<Expression>,
    },
    LogicalNot {
        operator: Lexeme,
        operand: Box<Expression>,
    },
    Positive {
        operator: Lexeme,
        operand: Box<Expression>,
    },
    BitNot {
        operator: Lexeme,
        operand: Box<Expression>,
    },
    Negate {
        operator: Lexeme,
        operand: Box<Expression>,
    },
    Binary {
        op: IntegerOp,
        operator: Lexeme,
        left: Box<Expression>,
        right: Box<Expression>,
    },
    Compare {
        left: Box<Expression>,
        first: Box<Comparison>,
        rest: Vec<Comparison>,
    },
}

impl Expression {
    pub(crate) fn position(&self) -> Position {
        match self {
            Self::Unit(position)
            | Self::Assignment { position, .. }
            | Self::Block { position, .. } => *position,
            Self::Number(token)
            | Self::Char(token)
            | Self::Str(token)
            | Self::Name(token)
            | Self::SpecializedFunction(token, _) => token.position,
            Self::Lambda { position, .. }
            | Self::Bool { position, .. }
            | Self::Tuple { position, .. }
            | Self::Vector { position, .. }
            | Self::RepeatVector { position, .. }
            | Self::Coalesce { position, .. }
            | Self::Index { position, .. } => *position,
            Self::Record { name, .. } | Self::Field { name, .. } => name.position,
            Self::Variant { owner, .. } => owner.name.position,
            Self::Call(call) | Self::ThreeWay(call) => call.name.position,
            Self::Match(expr) => expr.position,
            Self::If { origin, .. } => match origin {
                IfOrigin::Written(position) | IfOrigin::Logical(position) => *position,
            },
            Self::LogicalNot { operator, .. }
            | Self::Positive { operator, .. }
            | Self::BitNot { operator, .. }
            | Self::Negate { operator, .. }
            | Self::Binary { operator, .. } => operator.position,
            Self::Compare { first, .. } => first.operator.position,
        }
    }
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Comparison {
    pub(crate) op: ComparisonOp,
    pub(crate) operator: Lexeme,
    pub(crate) right: Expression,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum IfOrigin {
    Written(Position),
    Logical(Position),
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug))]
pub(crate) enum ComparisonOp {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Debug))]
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

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Lexeme {
    pub(crate) text: String,
    pub(crate) position: Position,
}
