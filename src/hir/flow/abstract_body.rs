//! Reachability before specialization. Track jumps with the same loop depths
//! as HIR, but leave type-dependent conditions open and never enter closures.
use super::Jump;
type Flow = super::Flow<'static>;
use crate::syntax::ast::{self, Condition, Expression as E, Lexeme, Statement as S};

pub(in crate::hir) fn reaches_tail(stmts: &[S]) -> bool {
    Walker::default().block(stmts).next
}

#[derive(Default)]
struct Walker<'a> {
    labels: Vec<Option<&'a str>>,
}

impl<'a> Walker<'a> {
    fn block(&mut self, stmts: &'a [S]) -> Flow {
        stmts
            .iter()
            .fold(Flow::next(), |f, s| f.then(|| self.statement(s)))
    }

    fn jump(&self, label: &Option<Lexeme>, kind: fn(usize) -> Jump) -> Flow {
        let depth = label.as_ref().map_or(0, |l| {
            self.labels
                .iter()
                .rev()
                .position(|name| *name == Some(&l.text))
                .unwrap_or(self.labels.len())
        });
        Flow {
            next: false,
            jumps: [kind(depth)].into(),
            returned: Vec::new(),
        }
    }

    fn condition(&mut self, c: &'a Condition) -> (Flow, Option<bool>) {
        match c {
            Condition::Expression(E::Bool { value, .. }) => (Flow::next(), Some(*value)),
            Condition::Expression(e) | Condition::Pattern { value: e, .. } => (self.expr(e), None),
        }
    }

    fn branches<T>(
        &mut self,
        c: &'a Condition,
        yes: &'a T,
        no: &'a T,
        visit: fn(&mut Self, &'a T) -> Flow,
    ) -> Flow {
        let (test, known) = self.condition(c);
        test.then(|| match known {
            Some(true) => visit(self, yes),
            Some(false) => visit(self, no),
            None => {
                let mut either = visit(self, yes);
                either.merge(visit(self, no));
                either
            }
        })
    }

    fn matching<T>(&mut self, m: &'a ast::Match<T>, visit: fn(&mut Self, &'a T) -> Flow) -> Flow {
        self.expr(&m.subject).then(|| {
            let mut result = Flow::default();
            for (pattern, body) in &m.arms {
                let guard = pattern
                    .guard
                    .as_ref()
                    .map_or_else(Flow::next, |e| self.expr(e));
                result.merge(guard.then(|| visit(self, body)));
            }
            result
        })
    }

    fn statement(&mut self, s: &'a S) -> Flow {
        match s {
            S::Return { value, .. } => value
                .as_ref()
                .map_or_else(Flow::next, |e| self.expr(e))
                .then(Flow::default),
            S::Break(_, label) => self.jump(label, Jump::Break),
            S::Continue(_, label) => self.jump(label, Jump::Continue),
            S::Block(body) => self.block(body),
            S::If {
                condition,
                then_block,
                else_block,
            } => self.branches(condition, then_block, else_block, |w, b| w.block(b)),
            S::Match(m) => self.matching(m, |w, b| w.block(b)),
            S::While {
                label,
                condition,
                body,
                else_block,
                test_after_body,
            } => {
                self.labels.push(label.as_ref().map(|n| n.text.as_str()));
                let (test, known) = self.condition(condition);
                let path = self.block(body);
                self.labels.pop();
                super::loop_exits(*test_after_body, known, test, path, || {
                    self.block(else_block)
                })
            }
            S::For {
                label,
                body,
                else_block,
                ..
            } => {
                self.labels.push(label.as_ref().map(|n| n.text.as_str()));
                let mut exits = self.block(body).leave_loop();
                self.labels.pop();
                exits.merge(self.block(else_block));
                exits
            }
            S::Let { value, .. } | S::Discard(value) => self.expr(value),
            S::Assign(a) => self.assignment(a),
            S::Call(c) => self.call(c),
            S::Read(inputs) => inputs
                .iter()
                .fold(Flow::next(), |f, i| f.then(|| self.values(&i.lengths))),
            S::Write(xs, _) => self.values(xs),
            _ => Flow::next(),
        }
    }

    fn call(&mut self, call: &'a ast::Call) -> Flow {
        call.callee
            .as_ref()
            .map_or_else(Flow::next, |e| self.expr(e))
            .then(|| self.values(&call.arguments))
    }

    fn assignment(&mut self, a: &'a ast::Assignment) -> Flow {
        a.indices
            .iter()
            .fold(Flow::next(), |f, p| match p {
                ast::Projection::Index(_, e) => f.then(|| self.expr(e)),
                ast::Projection::Field(_) => f,
            })
            .then(|| self.expr(&a.value))
    }

    fn values(&mut self, xs: &'a [E]) -> Flow {
        xs.iter().fold(Flow::next(), |f, e| f.then(|| self.expr(e)))
    }

    fn expr(&mut self, e: &'a E) -> Flow {
        match e {
            E::Block {
                statements, tail, ..
            } => self.block(statements).then(|| self.expr(tail)),
            E::If {
                condition,
                then_value,
                else_value,
                ..
            } => self.branches(
                condition,
                then_value.as_ref(),
                else_value.as_ref(),
                Self::expr,
            ),
            E::Match(m) => self.matching(m, Self::expr),
            E::Call(c) | E::ThreeWay(c) => self.call(c),
            E::Record { fields, .. } => fields
                .iter()
                .fold(Flow::next(), |f, (_, e)| f.then(|| self.expr(e))),
            E::RepeatVector { value, length, .. } => self.expr(value).then(|| self.expr(length)),
            E::Compare { left, first, rest } => {
                self.expr(left).then(|| self.expr(&first.right)).then(|| {
                    let mut optional = rest
                        .iter()
                        .fold(Flow::next(), |f, c| f.then(|| self.expr(&c.right)));
                    optional.next = true;
                    optional
                })
            }
            E::Tuple { elements, .. }
            | E::Vector { elements, .. }
            | E::Variant {
                payload: elements, ..
            } => self.values(elements),
            E::Assignment { target, .. } => self.assignment(target),
            E::Binary { left, right, .. }
            | E::Index {
                vector: left,
                index: right,
                ..
            } => self.expr(left).then(|| self.expr(right)),
            E::Negate { operand, .. }
            | E::Positive { operand, .. }
            | E::LogicalNot { operand, .. }
            | E::BitNot { operand, .. }
            | E::Field {
                receiver: operand, ..
            }
            | E::Coalesce {
                option: operand, ..
            } => self.expr(operand),
            _ => Flow::next(),
        }
    }
}
