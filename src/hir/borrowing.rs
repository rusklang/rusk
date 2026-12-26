// A value parameter can use a borrowed slot when the body only reads it.
// Functions with explicit references may mutate a second alias to the argument.
use super::{
    Argument, Call, ForSource, Function, LocalId, Match, Pattern, Projection, SequenceTarget,
    Statement, Type, Value,
};

impl Function {
    pub(crate) fn borrowed_parameters(&self) -> Vec<bool> {
        let has_references = self.ref_parameters.contains(&true);
        (0..self.ref_parameters.len())
            .map(|i| {
                !has_references
                    && !matches!(
                        self.locals[i],
                        Type::Function(_)
                            | Type::Unit
                            | Type::Int
                            | Type::Int128
                            | Type::Float
                            | Type::Char
                            | Type::Bool
                            | Type::Enum(_)
                    )
                    && !writes(&self.statements, LocalId(i))
            })
            .collect()
    }
}

impl Argument {
    pub(crate) fn may_write(&self, local: LocalId) -> bool {
        match self {
            Self::Value(value) => value.may_write(local),
            Self::Ref(id) | Self::FieldRef { root: id, .. } => *id == local,
        }
    }
}

pub(crate) fn writes(block: &[Statement], local: LocalId) -> bool {
    use Statement::*;
    block.iter().any(|statement| match statement {
        Uninitialized { local: id, .. } => *id == local,
        Assign { destination, value }
        | Update {
            destination, value, ..
        } => *destination == local || value.may_write(local),
        SetIndex {
            vector,
            indices,
            value,
            ..
        } => *vector == local || path_writes(indices, local) || value.may_write(local),
        Push { vector, value, .. } => vector.may_write(local) || value.may_write(local),
        Write(values, _) => values.iter().any(|o| {
            o.value.may_write(local)
                || (matches!(o.writer, Some((_, true, _)))
                    && matches!(o.value, Value::Local(id, _) if id == local))
        }),
        Return(value, _) => value.as_ref().is_some_and(|v| v.may_write(local)),
        PendingIndex(update) => {
            update.vector == local
                || update
                    .read
                    .as_ref()
                    .is_some_and(|r| r.getter.may_write(local))
                || writes(&update.inner, local)
                || update.setter.may_write(local)
        }
        Call(call) => call.may_write(local),
        Discard(v) | Assert(v, _, _) => v.may_write(local),
        ReadScalar { destination, .. } => *destination == local,
        ReadVector {
            destination,
            lengths,
            ..
        } => *destination == local || lengths.iter().any(|v| v.may_write(local)),
        While {
            condition,
            body,
            else_block,
            ..
        }
        | If {
            condition,
            then_block: body,
            else_block,
        } => condition.may_write(local) || writes(body, local) || writes(else_block, local),
        For {
            source,
            destination,
            body,
            else_block,
        } => {
            let bounds_write = match source {
                ForSource::Sequence(v) => v.may_write(local),
                ForSource::Cursor(c) => {
                    c.local == local
                        || c.initial.may_write(local)
                        || c.condition.may_write(local)
                        || c.next.may_write(local)
                }
                ForSource::Range {
                    start, end, step, ..
                } => {
                    start.may_write(local)
                        || end.may_write(local)
                        || step.as_ref().is_some_and(|(v, _)| v.may_write(local))
                }
            };
            *destination == local
                || bounds_write
                || writes(body, local)
                || writes(else_block, local)
        }
        Match(branches) => branches.may_write(local, |body| writes(body, local)),
        Break(_) | Continue(_) => false,
    })
}

impl Call {
    fn may_write(&self, local: LocalId) -> bool {
        self.receiver.as_ref().is_some_and(|v| v.may_write(local))
            || self.arguments.iter().any(|a| a.may_write(local))
    }
}

impl Pattern {
    fn binds(&self, local: LocalId) -> bool {
        match self {
            Self::Bind(id) => *id == local,
            Self::Fields(items) => items.iter().any(|(_, item)| item.binds(local)),
            Self::Or(items) => items.iter().any(|item| item.binds(local)),
            Self::Some(inner) | Self::Variant { inner, .. } => inner.binds(local),
            Self::Literal(_) | Self::Wildcard | Self::None => false,
        }
    }
}

impl Value {
    pub(crate) fn may_write(&self, local: LocalId) -> bool {
        match self {
            Self::Block { statements, tail } => writes(statements, local) || tail.may_write(local),
            Self::Unit | Self::Constant(_) | Self::Unreachable(_) => false,
            Self::Call { call, .. } => call.may_write(local),
            Self::Compare {
                left, right, rest, ..
            } => {
                left.may_write(local)
                    || right.may_write(local)
                    || rest.iter().any(|(_, value)| value.may_write(local))
            }
            Self::Contains {
                sequence: left,
                needle: right,
            }
            | Self::NormalizedIndex {
                index: left,
                length: right,
                ..
            }
            | Self::Overflowing { left, right, .. }
            | Self::Binary { left, right, .. } => left.may_write(local) || right.may_write(local),
            Self::If {
                condition,
                then_value,
                else_value,
                ..
            } => {
                condition.may_write(local)
                    || then_value.may_write(local)
                    || else_value.may_write(local)
            }
            Self::Record { fields, .. } => fields.iter().any(|(_, value)| value.may_write(local)),
            Self::Field { receiver, .. } => receiver.may_write(local),
            Self::Index { vector, index, .. } => vector.may_write(local) || index.may_write(local),
            Self::RepeatVector { value, length, .. } => {
                value.may_write(local) || length.may_write(local)
            }
            Self::Length(value)
            | Self::CountBits(_, value)
            | Self::FloatBits { value, .. }
            | Self::Convert { value, .. } => value.may_write(local),
            Self::Pop { vector, .. } => vector.may_write(local),
            Self::Vector { elements, .. } => elements.iter().any(|value| value.may_write(local)),
            Self::Optional { value, .. } => value.as_ref().is_some_and(|v| v.may_write(local)),
            Self::Unwrap { option, .. } => option.may_write(local),
            Self::WithLocal { value, body, .. } => value.may_write(local) || body.may_write(local),
            Self::Match { branches, .. } => branches.may_write(local, |body| body.may_write(local)),
            Self::Matches { subject, pattern } => pattern.binds(local) || subject.may_write(local),
            Self::TryRead { .. }
            | Self::ReadLine(_)
            | Self::Function(_)
            | Self::Variant { .. }
            | Self::Local(..)
            | Self::Float(_)
            | Self::Int128(_)
            | Self::Int(_)
            | Self::Char(_)
            | Self::Bool(_)
            | Self::Str { .. } => false,
        }
    }
}

fn path_writes(path: &[Projection], local: LocalId) -> bool {
    path.iter()
        .any(|p| matches!(p, Projection::Index(_, v) if v.may_write(local)))
}

impl SequenceTarget {
    fn may_write(&self, local: LocalId) -> bool {
        self.root == local || path_writes(&self.path, local)
    }
}

impl<T> Match<T> {
    fn may_write(&self, local: LocalId, body_writes: impl Fn(&T) -> bool) -> bool {
        self.subject.may_write(local)
            || self.arms.iter().any(|arm| {
                arm.pattern.binds(local)
                    || arm
                        .guard
                        .as_ref()
                        .is_some_and(|guard| guard.may_write(local))
                    || body_writes(&arm.body)
            })
    }
}
