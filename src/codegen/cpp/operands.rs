use super::*;

pub(super) fn operand(value: Operand) -> String {
    match value {
        Operand::Float(n) => format!("std::bit_cast<double>(std::uint64_t{{{}ULL}})", n.to_bits()),
        Operand::Int128(value) => {
            let bits = value as u128;
            format!(
                "from_bits((u128{{{}ULL}} << 64) | u128{{{}ULL}})",
                bits >> 64,
                bits as u64
            )
        }
        Operand::Int(i64::MIN) => "min_int".into(),
        Operand::Int(value) => format!("i64{{{value}LL}}"),
        Operand::Char(value) => format!("byte{{{value}}}"),
        Operand::Bool(value) => value.to_string(),
        Operand::Local(LocalId(index)) => format!("v{index}"),
    }
}

pub(super) fn string_literal(value: &str) -> String {
    let mut literal = String::from("\"");
    for byte in value.bytes() {
        match byte {
            b' '..=b'~' if byte != b'\\' && byte != b'"' => literal.push(char::from(byte)),
            _ => write!(literal, "\\{byte:03o}").unwrap(),
        }
    }
    literal.push('"');
    literal
}

pub(super) fn sequence_path(path: &SequencePath) -> String {
    let mut result = operand(path.root);
    for &index in &path.indices {
        match index {
            PathStep::Index(index) => {
                write!(result, "[static_cast<std::size_t>({})]", operand(index))
            }
            PathStep::Field { index, .. } => write!(result, "->f{index}"),
        }
        .unwrap();
    }
    result
}

pub(super) fn binary(op: BinaryOp, left: Operand, right: Operand) -> String {
    let left = operand(left);
    let right = operand(right);
    let operator = match op {
        BinaryOp::FloatAdd => "+",
        BinaryOp::FloatSub => "-",
        BinaryOp::FloatMul => "*",
        BinaryOp::FloatDiv => "/",
        BinaryOp::FloatPower => return format!("std::pow({left}, {right})"),
        BinaryOp::Add => return format!("add({left}, {right})"),
        BinaryOp::Sub => return format!("sub({left}, {right})"),
        BinaryOp::UnsignedDiv => return format!("from_bits(bits({left}) / bits({right}))"),
        BinaryOp::UnsignedRem => return format!("from_bits(bits({left}) % bits({right}))"),
        BinaryOp::UnsignedGreaterEqual => return format!("bits({left}) >= bits({right})"),
        BinaryOp::ShiftLeft => return format!("shift_left({left}, {right})"),
        BinaryOp::SignedDiv => return format!("signed_div({left}, {right})"),
        BinaryOp::SignedRem => return format!("signed_rem({left}, {right})"),
        BinaryOp::LessThan => "<",
        BinaryOp::LessEqual => "<=",
        BinaryOp::GreaterThan => ">",
        BinaryOp::GreaterEqual => ">=",
        BinaryOp::Equal => "==",
        BinaryOp::NotEqual => "!=",
        BinaryOp::BitAnd => "&",
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
        BinaryOp::ArithmeticShiftRight => return format!("shift_right({left}, {right})"),
        BinaryOp::BoolAnd => "&&",
        BinaryOp::BoolOr => "||",
    };
    format!("{left} {operator} {right}")
}

pub(super) fn location(
    function: &Function,
    position: crate::source::Position,
    sources: &SourceFiles,
) -> String {
    if function.track_caller {
        "caller".into()
    } else {
        string_literal(&position.diagnostic(sources, ""))
    }
}
