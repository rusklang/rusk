use super::{Argument, Call, ForSource, Match, Projection, Statement, Value};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Jump {
    Break(usize),
    Continue(usize),
}

#[derive(Default)]
pub(crate) struct Flow<'a> {
    pub(super) returned: Vec<(&'a Value, crate::source::Position)>,
    pub(crate) next: bool,
    jumps: BTreeSet<Jump>,
}

impl Flow<'_> {
    pub(crate) fn reaches_test(&self) -> bool {
        self.next || self.jumps.contains(&Jump::Continue(0))
    }

    pub(crate) fn breaks_current_loop(&self) -> bool {
        self.jumps.contains(&Jump::Break(0))
    }

    fn next() -> Self {
        Self {
            next: true,
            ..Self::default()
        }
    }

    fn then(mut self, effect: impl FnOnce() -> Self) -> Self {
        if self.next {
            let later = effect();
            self.next = later.next;
            self.jumps.extend(later.jumps);
            self.returned.extend(later.returned);
        }
        self
    }

    fn merge(&mut self, other: Self) {
        self.next |= other.next;
        self.jumps.extend(other.jumps);
        self.returned.extend(other.returned);
    }

    // Consume jumps targeting this loop and carry the others into the enclosing scope.
    fn leave_loop(self) -> Self {
        let next = self.breaks_current_loop();
        let jumps = self
            .jumps
            .into_iter()
            .filter_map(|jump| match jump {
                Jump::Break(depth) => depth.checked_sub(1).map(Jump::Break),
                Jump::Continue(depth) => depth.checked_sub(1).map(Jump::Continue),
            })
            .collect();
        Self {
            next,
            jumps,
            returned: self.returned,
        }
    }
}

// Only natural termination reaches the else block. Loop-local jumps are
// consumed at this boundary, including jumps inside the condition.
fn loop_exits<'a>(
    after: bool,
    known: Option<bool>,
    test: Flow<'a>,
    body: Flow<'a>,
    otherwise: impl FnOnce() -> Flow<'a>,
) -> Flow<'a> {
    let can_test = !after || body.reaches_test();
    let mut exits = if after || (test.next && known != Some(false)) {
        body.leave_loop()
    } else {
        Flow::default()
    };
    if can_test {
        if test.next && known != Some(true) {
            exits.merge(otherwise());
        }
        exits.merge(test.leave_loop());
    }
    exits
}

pub(crate) fn flow(statements: &[Statement]) -> Flow<'_> {
    statements.iter().fold(Flow::next(), |path, stmt| {
        path.then(|| statement_flow(stmt))
    })
}

fn values<'a>(items: impl IntoIterator<Item = &'a Value>) -> Flow<'a> {
    items
        .into_iter()
        .fold(Flow::next(), |path, item| path.then(|| value_flow(item)))
}

fn projections(path: &[Projection]) -> Flow<'_> {
    values(path.iter().filter_map(|part| match part {
        Projection::Index(_, index) => Some(index),
        Projection::Field { .. } | Projection::PendingField(_) => None,
    }))
}

fn call_flow(call: &Call) -> Flow<'_> {
    values(
        call.receiver
            .iter()
            .map(Box::as_ref)
            .chain(call.arguments.iter().filter_map(|arg| match arg {
                Argument::Value(value) => Some(value),
                _ => None,
            })),
    )
}

fn branches<'a>(
    condition: &'a Value,
    yes: impl FnOnce() -> Flow<'a>,
    no: impl FnOnce() -> Flow<'a>,
) -> Flow<'a> {
    value_flow(condition).then(|| match condition {
        Value::Bool(true) => yes(),
        Value::Bool(false) => no(),
        _ => {
            let mut either = yes();
            either.merge(no());
            either
        }
    })
}

fn matching<'a, T>(arms: &'a Match<T>, body: impl Fn(&'a T) -> Flow<'a>) -> Flow<'a> {
    value_flow(&arms.subject).then(|| {
        let mut either = Flow::default();
        for arm in arms.reachable() {
            let path = values(&arm.guard).then(|| body(&arm.body));
            either.merge(path);
        }
        either
    })
}

pub(crate) fn value_flow(value: &Value) -> Flow<'_> {
    use Value::*;
    match value {
        Unreachable(_) => Flow::default(),
        Block { statements, tail } => flow(statements).then(|| value_flow(tail)),
        Match { branches, .. } => matching(branches, value_flow),
        If {
            condition,
            then_value,
            else_value,
            ..
        } => branches(
            condition,
            || value_flow(then_value),
            || value_flow(else_value),
        ),
        WithLocal { value, body, .. } => value_flow(value).then(|| value_flow(body)),
        Call { call, .. } => call_flow(call),
        Record { fields, .. } => values(fields.iter().map(|(_, v)| v)),
        Vector { elements, .. } => values(elements),
        Optional { value, .. } => values(value.iter().map(Box::as_ref)),
        Compare {
            left, right, rest, ..
        } => {
            let first = value_flow(left).then(|| value_flow(right));
            first.then(|| {
                // Every comparison after the first can be skipped on a false prefix.
                let mut path = values(rest.iter().map(|(_, v)| v));
                path.next = true;
                path
            })
        }
        Binary { left, right, .. }
        | NormalizedIndex {
            index: left,
            length: right,
            ..
        }
        | Overflowing { left, right, .. }
        | Index {
            vector: left,
            index: right,
            ..
        }
        | RepeatVector {
            value: left,
            length: right,
            ..
        }
        | Contains {
            sequence: left,
            needle: right,
        } => value_flow(left).then(|| value_flow(right)),
        Field {
            receiver: value, ..
        }
        | Unwrap { option: value, .. }
        | Matches { subject: value, .. }
        | Length(value)
        | CountBits(_, value)
        | FloatBits { value, .. }
        | Convert { value, .. } => value_flow(value),
        Pop { vector, .. } => projections(&vector.path),
        Unit
        | Constant(_)
        | Local(..)
        | Function(_)
        | Variant { .. }
        | Int(_)
        | Int128(_)
        | Bool(_)
        | Char(_)
        | Float(_)
        | Str { .. }
        | ReadLine(_)
        | TryRead { .. } => Flow::next(),
    }
}

pub(crate) fn statement_flow(statement: &Statement) -> Flow<'_> {
    match statement {
        Statement::Uninitialized { .. } => Flow::next(),
        Statement::Return(value, at) => {
            let mut path = values(value);
            if path.next
                && let (Some(value), Some(at)) = (value, at)
            {
                path.returned.push((value, *at));
            }
            path.next = false;
            path
        }
        Statement::Continue(depth) => Flow {
            next: false,
            returned: Vec::new(),
            jumps: BTreeSet::from([Jump::Continue(*depth)]),
        },
        Statement::Break(depth) => Flow {
            next: false,
            returned: Vec::new(),
            jumps: BTreeSet::from([Jump::Break(*depth)]),
        },
        Statement::Match(arms) => matching(arms, |body| flow(body)),
        Statement::If {
            condition,
            then_block,
            else_block,
        } => branches(condition, || flow(then_block), || flow(else_block)),
        Statement::While {
            test_after_body,
            condition,
            body,
            else_block,
        } => {
            let known = if let Value::Bool(value) = condition {
                Some(*value)
            } else {
                None
            };
            loop_exits(
                *test_after_body,
                known,
                value_flow(condition),
                flow(body),
                || flow(else_block),
            )
        }
        Statement::For {
            source,
            body,
            else_block,
            ..
        } => {
            let bounds = match source {
                ForSource::Sequence(source) => value_flow(source),
                // has_next and next only take the hidden cursor slot.
                ForSource::Cursor(cursor) => value_flow(&cursor.initial),
                ForSource::Range {
                    start, end, step, ..
                } => values(
                    [start, end]
                        .into_iter()
                        .chain(step.iter().map(|(v, _)| v.as_ref())),
                ),
            };
            bounds.then(|| {
                let mut exits = flow(body).leave_loop();
                exits.merge(flow(else_block));
                exits
            })
        }
        Statement::Assign { value, .. }
        | Statement::Update { value, .. }
        | Statement::Discard(value)
        | Statement::Assert(value, ..) => value_flow(value),
        Statement::SetIndex { indices, value, .. } => {
            projections(indices).then(|| value_flow(value))
        }
        Statement::Push { vector, value, .. } => {
            projections(&vector.path).then(|| value_flow(value))
        }
        Statement::PendingIndex(update) => {
            let read = update
                .read
                .as_ref()
                .map_or_else(Flow::next, |r| call_flow(&r.getter));
            read.then(|| flow(&update.inner))
                .then(|| call_flow(&update.setter))
        }
        Statement::Call(call) => call_flow(call),
        Statement::Write(items, _) => values(items.iter().map(|o| &o.value)),
        Statement::ReadVector { lengths, .. } => values(lengths),
        Statement::ReadScalar { .. } => Flow::next(),
    }
}
