//! Pattern tests borrow the subject. Bound locals own independent copies,
//! so a failed guard can mutate them without changing later alternatives.
use super::*;

impl FunctionEmitter<'_> {
    pub(super) fn some(&mut self, t: &Type, x: &str, pos: Position) -> Result<String> {
        let ty = self.repr(t)?;
        let loc = self.location(pos);
        let id = self.layout(&Type::option_of(t.clone()));
        let p = self.instruction(format!(
            "alloc sizeof($Box{id}), align 16, on_fail \"array allocation failed\", {loc}"
        ));
        self.emit(format!("store {ty} {x}, {p}"));
        let refs = self.instruction(format!("fieldptr $Box{id}, {p}, 1"));
        self.emit(format!("store i64 1, {refs}"));
        Ok(p)
    }

    pub(super) fn option_helper(&mut self, id: usize, child: &Type, copy: bool) -> Result<()> {
        let ty = self.repr(child)?;
        let empty = self.instruction("eq ptr %src, null");
        self.branch(&empty, "^absent", "^present");
        self.block("^absent");
        self.emit(if copy { "ret null" } else { "ret" });
        self.block("^present");
        let refs = self.instruction(format!("fieldptr $Box{id}, %src, 1"));
        let n = self.instruction(format!("load i64, {refs}"));
        if copy {
            let next = self.fresh();
            let overflow = self.fresh();
            self.emit(format!(
                "{next}, {overflow} = uadd.with.overflow i64 {n}, 1"
            ));
            self.emit(format!("trap_if {overflow}, \"array allocation failed\""));
            self.emit(format!("store i64 {next}, {refs}"));
            self.emit("ret %src");
        } else {
            let next = self.instruction(format!("sub i64 {n}, 1"));
            self.emit(format!("store i64 {next}, {refs}"));
            let last = self.instruction(format!("eq i64 {next}, 0"));
            self.branch(&last, "^destroy", "^absent");
            self.block("^destroy");
            let x = self.instruction(format!("load {ty}, %src"));
            self.drop_value(child, &x);
            self.emit("free %src");
            self.emit("ret");
        }
        Ok(())
    }

    fn require(&mut self, test: &str, fail: &str) {
        let ok = self.label();
        self.branch(test, &ok, fail);
        self.block(&ok);
    }

    fn present(&mut self, p: &str, t: &Type, inner: &Pattern, fail: &str) -> Result<()> {
        let test = self.instruction(format!("ne ptr {p}, null"));
        self.require(&test, fail);
        if !matches!(inner, Pattern::Wildcard) {
            let ty = self.repr(t)?;
            let value = self.instruction(format!("load {ty}, {p}"));
            self.pattern(t, &value, inner, fail)?;
        }
        Ok(())
    }

    // On success continue in the current block. On failure branch directly
    // to the next alternative without inspecting any inactive payload.
    fn pattern(&mut self, t: &Type, x: &str, pattern: &Pattern, fail: &str) -> Result<()> {
        match pattern {
            Pattern::Wildcard => {}
            Pattern::Bind(id) => {
                let value = self.copy_value(t, x);
                self.store(*id, &value)?;
            }
            Pattern::Fields(fields) => {
                let ty = self.repr(t)?;
                for (i, (child, nested)) in fields.iter().enumerate() {
                    if matches!(nested, Pattern::Wildcard) {
                        continue;
                    }
                    let value = self.instruction(format!("extract {ty} {x}, {i}"));
                    self.pattern(child, &value, nested, fail)?;
                }
            }
            Pattern::Or(items) => {
                let done = self.label();
                for (i, item) in items.iter().enumerate() {
                    if i + 1 == items.len() {
                        self.pattern(t, x, item, fail)?;
                    } else {
                        let next = self.label();
                        self.pattern(t, x, item, &next)?;
                        self.jump(&done);
                        self.block(&next);
                    }
                }
                self.jump(&done);
                self.block(&done);
            }
            Pattern::Literal(v) => {
                let y = self.value(v)?;
                let test = if *t == Type::Str {
                    let order = self.order(x, &y, t)?;
                    self.drop_value(t, &y);
                    self.instruction(format!("eq i64 {order}, 0"))
                } else if *t == Type::Float {
                    self.instruction(format!("feq f64 {x}, {y}"))
                } else {
                    self.instruction(format!("eq {} {x}, {y}", scalar(t)?))
                };
                self.require(&test, fail);
            }
            Pattern::None => {
                let empty = self.instruction(format!("eq ptr {x}, null"));
                self.require(&empty, fail);
            }
            Pattern::Some(inner) => {
                let child = t
                    .option_element()
                    .ok_or("expected Option pattern subject")?;
                self.present(x, &child, inner, fail)?;
            }
            Pattern::Variant {
                index,
                element,
                inner,
            } => {
                let ty = self.repr(t)?;
                let p = self.instruction(format!("extract {ty} {x}, {index}"));
                self.present(&p, element, inner, fail)?;
            }
        }
        Ok(())
    }

    pub(super) fn matches(&mut self, subject: &Value, pattern: &Pattern) -> Result<String> {
        let t = subject.ty(self.locals);
        let x = self.value(subject)?;
        let fail = self.label();
        let join = self.label();
        self.pattern(&t, &x, pattern, &fail)?;
        self.jump(&format!("{join}(1)"));
        self.block(&fail);
        self.jump(&format!("{join}(0)"));
        let test = self.fresh();
        self.block(&format!("{join}({test}: i1)"));
        self.drop_value(&t, &x);
        Ok(test)
    }

    fn arms<T>(
        &mut self,
        m: &Match<T>,
        join: &str,
        body: impl Fn(&mut Self, &T, &str) -> Result<bool>,
    ) -> Result<bool> {
        let t = m.subject.ty(self.locals);
        let x = self.value(&m.subject)?;
        let mut falls_through = false;
        for arm in m.reachable() {
            let next = self.label();
            self.pattern(&t, &x, &arm.pattern, &next)?;
            if let Some(guard) = &arm.guard {
                let accepted = self.label();
                let mark = self.snapshots.len();
                self.protect(&t, &x);
                self.condition(guard, &accepted, &next)?;
                self.snapshots.truncate(mark);
                self.block(&accepted);
            }
            if arm.reach == ArmReach::GuardOnly {
                self.emit("unreachable");
            } else {
                self.drop_value(&t, &x);
                falls_through |= body(self, &arm.body, join)?;
            }
            self.block(&next);
        }
        // Exhaustiveness has been checked by the front end.
        self.emit("unreachable");
        Ok(falls_through)
    }

    pub(super) fn match_statement(&mut self, m: &Match<Vec<Statement>>) -> Result<bool> {
        let join = self.label();
        let next = self.arms(m, &join, |this, statements, join| {
            let next = this.statements(statements)?;
            if next {
                this.jump(join);
            }
            Ok(next)
        })?;
        if next {
            self.block(&join);
        }
        Ok(next)
    }

    pub(super) fn match_value(&mut self, m: &Match<Value>, result: &Type) -> Result<String> {
        let join = self.label();
        self.arms(m, &join, |this, v, join| {
            let x = this.value(v)?;
            this.jump(&format!("{join}({x})"));
            Ok(true)
        })?;
        let x = self.fresh();
        self.block(&format!("{join}({x}: {})", self.repr(result)?));
        Ok(x)
    }
}
