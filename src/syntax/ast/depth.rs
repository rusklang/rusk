//! Check the height after precedence and parentheses have been resolved.
//! Separate operands of a tuple, a call or a comparison chain are siblings.
use super::{Condition, Expression, Projection};
use crate::syntax::parser::MAX_DEPTH;

impl Expression {
    pub(super) fn exceeds_depth(&self, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return true;
        }
        let deep = |value: &Expression| value.exceeds_depth(depth + 1);
        match self {
            Self::Unit(_)
            | Self::Number(_)
            | Self::Char(_)
            | Self::Str(_)
            | Self::Bool { .. }
            | Self::Name(_)
            | Self::SpecializedFunction(..) => false,
            Self::Positive { operand, .. }
            | Self::BitNot { operand, .. }
            | Self::LogicalNot { operand, .. }
            | Self::Negate { operand, .. }
            | Self::Lambda { body: operand, .. }
            | Self::Field {
                receiver: operand, ..
            }
            | Self::Block { tail: operand, .. } => deep(operand),
            Self::Binary { left, right, .. }
            | Self::Index {
                vector: left,
                index: right,
                ..
            }
            | Self::Coalesce {
                option: left,
                fallback: right,
                ..
            }
            | Self::RepeatVector {
                value: left,
                length: right,
                ..
            } => deep(left) || deep(right),
            Self::Vector { elements, .. }
            | Self::Tuple { elements, .. }
            | Self::Variant {
                payload: elements, ..
            } => elements.iter().any(deep),
            Self::Record { fields, .. } => fields.iter().any(|(_, value)| deep(value)),
            Self::Call(call) | Self::ThreeWay(call) => {
                call.callee.as_deref().is_some_and(deep) || call.arguments.iter().any(deep)
            }
            Self::Compare { left, first, rest } => {
                deep(left) || deep(&first.right) || rest.iter().any(|part| deep(&part.right))
            }
            Self::If {
                condition,
                then_value,
                else_value,
                ..
            } => {
                let test = match condition.as_ref() {
                    Condition::Expression(value) => deep(value),
                    Condition::Pattern { value, pattern } => {
                        deep(value) || pattern.guard.as_deref().is_some_and(deep)
                    }
                };
                test || deep(then_value) || deep(else_value)
            }
            Self::Match(m) => {
                deep(&m.subject)
                    || m.arms.iter().any(|(pattern, body)| {
                        pattern.guard.as_deref().is_some_and(deep) || deep(body)
                    })
            }
            Self::Assignment { target, .. } => {
                deep(&target.value)
                    || target
                        .indices
                        .iter()
                        .any(|index| matches!(index, Projection::Index(_, expr) if deep(expr)))
            }
        }
    }
}
