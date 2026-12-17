//! Only fold operations whose semantics are independent of the target.
//! Checked operations produce both outputs, preserving the original failure edge.
use super::{BinaryOp, CheckedOp, Operand, Operation};

pub(super) fn checked(op: CheckedOp, a: Operand, b: Operand) -> Option<(Operand, bool)> {
    macro_rules! evaluate {
        ($left:expr, $right:expr, $kind:ident) => {{
            let (result, overflow) = match op {
                CheckedOp::Add => $left.overflowing_add($right),
                CheckedOp::Subtract => $left.overflowing_sub($right),
                CheckedOp::Multiply => $left.overflowing_mul($right),
            };
            Some((Operand::$kind(result), overflow))
        }};
    }
    match (a, b) {
        (Operand::Int(x), Operand::Int(y)) => evaluate!(x, y, Int),
        (Operand::Int128(x), Operand::Int128(y)) => evaluate!(x, y, Int128),
        _ => None,
    }
}

fn binary(op: BinaryOp, left: Operand, right: Operand) -> Option<Operand> {
    use BinaryOp::*;
    use Operand::*;
    macro_rules! compare {
        ($a:expr, $b:expr) => {
            Bool(match op {
                Equal => $a == $b,
                NotEqual => $a != $b,
                LessThan => $a < $b,
                LessEqual => $a <= $b,
                GreaterThan => $a > $b,
                GreaterEqual => $a >= $b,
                _ => return None,
            })
        };
    }
    macro_rules! integer {
        ($a:expr, $b:expr, $kind:ident, $unsigned:ty) => {{
            $kind(match op {
                Add => $a.wrapping_add($b),
                Sub => $a.wrapping_sub($b),
                SignedDiv => $a.checked_div($b)?,
                SignedRem => $a.checked_rem($b)?,
                UnsignedDiv => ($a as $unsigned).checked_div($b as $unsigned)? as _,
                UnsignedRem => ($a as $unsigned).checked_rem($b as $unsigned)? as _,
                UnsignedGreaterEqual => return Some(Bool(($a as $unsigned) >= ($b as $unsigned))),
                BitAnd => $a & $b,
                BitOr => $a | $b,
                BitXor => $a ^ $b,
                ShiftLeft => $a.checked_shl(u32::try_from($b).ok()?)?,
                ArithmeticShiftRight => $a.checked_shr(u32::try_from($b).ok()?)?,
                _ => return Some(compare!($a, $b)),
            })
        }};
    }
    Some(match (left, right) {
        (Int(a), Int(b)) => integer!(a, b, Int, u64),
        (Int128(a), Int128(b)) => integer!(a, b, Int128, u128),
        (Char(a), Char(b)) => compare!(a, b),
        (Bool(a), Bool(b)) => match op {
            BoolAnd => Bool(a && b),
            BoolOr => Bool(a || b),
            Equal => Bool(a == b),
            NotEqual => Bool(a != b),
            _ => return None,
        },
        _ => return None,
    })
}

pub(super) fn simplify(operation: &mut Operation) {
    use Operation::*;
    let (destination, value) = match *operation {
        Binary {
            destination,
            op,
            left,
            right,
        } => (destination, binary(op, left, right)),
        Select {
            destination,
            condition: Operand::Bool(test),
            if_true,
            if_false,
        } => (destination, Some(if test { if_true } else { if_false })),
        ZeroExtendToInt {
            destination,
            value: Operand::Bool(value),
        } => (destination, Some(Operand::Int(i64::from(value)))),
        ZeroExtendToInt {
            destination,
            value: Operand::Char(value),
        } => (destination, Some(Operand::Int(i64::from(value)))),
        _ => return,
    };
    if let Some(value) = value {
        *operation = Assign { destination, value };
    }
}
