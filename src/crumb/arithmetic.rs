use super::*;

impl FunctionEmitter<'_> {
    pub(super) fn compare(
        &mut self,
        first: Relation,
        left: &Value,
        right: &Value,
        rest: &[(Relation, Value)],
    ) -> Result<String> {
        let mut a = self.value(left)?;
        let t = left.ty(self.locals);
        let ty = self.repr(&t)?;
        let join = self.label();
        let mut test = String::new();
        for (i, (op, rhs)) in std::iter::once((first, right))
            .chain(rest.iter().map(|(r, v)| (*r, v)))
            .enumerate()
        {
            let b = self.following(&t, &a, rhs)?;
            let (op, hook) = match op {
                Relation::Native(op) => (op, None),
                Relation::Hook {
                    op,
                    function,
                    position,
                } => {
                    let mut leaf = &t;
                    while let Type::Vector(elem) = leaf {
                        leaf = elem;
                    }
                    // Use native ordering only when all leaves have built-in
                    // comparison and the vector method is from the library.
                    let builtin = matches!(t, Type::Vector(_))
                        && self.program.functions[function.0].track_caller
                        && matches!(
                            leaf,
                            Type::Int | Type::Int128 | Type::Bool | Type::Char | Type::Str
                        );
                    (op, (!builtin).then_some((function, position)))
                }
            };
            if let Some((function, position)) = hook {
                // The hook takes ownership. Preserve a chain's middle value
                // for the next comparison, including the short-circuit exit.
                let arg = if i < rest.len() {
                    self.copy_value(&t, &b)
                } else {
                    b.clone()
                };
                test = self.invoke(function, position, vec![a, arg])?;
                if matches!(op, ComparisonOp::NotEqual) {
                    test = self.instruction(format!("not i1 {test}"));
                }
            } else {
                use ComparisonOp::*;
                let prefix = match op {
                    _ if ty == "f64" => "f",
                    Equal | NotEqual => "",
                    _ if matches!(ty.as_str(), "i8" | "i1") => "u",
                    _ => "s",
                };
                let cmp = match op {
                    Equal => "eq",
                    NotEqual => "ne",
                    Less => "lt",
                    LessEqual => "le",
                    Greater => "gt",
                    GreaterEqual => "ge",
                };
                if ty == "$Seq" {
                    let order = self.order(&a, &b, &t)?;
                    self.drop_value(&t, &a);
                    test = self.instruction(format!("{prefix}{cmp} i64 {order}, 0"));
                    if i == rest.len() {
                        self.drop_value(&t, &b);
                    }
                } else {
                    scalar(&t)?;
                    test = self.instruction(format!("{prefix}{cmp} {ty} {a}, {b}"));
                }
            }
            if i < rest.len() {
                let next = self.label();
                if aggregate(&t) {
                    let failed = self.label();
                    self.branch(&test, &next, &failed);
                    self.block(&failed);
                    self.drop_value(&t, &b);
                    self.jump(&format!("{join}(0)"));
                } else {
                    self.branch(&test, &next, &format!("{join}(0)"));
                }
                self.block(&next);
            }
            a = b;
        }
        if rest.is_empty() {
            return Ok(test);
        }
        self.jump(&format!("{join}({test})"));
        let result = self.fresh();
        self.block(&format!("{join}({result}: i1)"));
        Ok(result)
    }

    pub(super) fn improves(&mut self, t: &Type, op: IntegerOp, a: &str, b: &str) -> Result<String> {
        let cmp = if matches!(op, IntegerOp::Minimum) {
            "lt"
        } else {
            "gt"
        };
        if t.sequence_element().is_some() {
            let order = self.order(b, a, t)?;
            return Ok(self.instruction(format!("s{cmp} i64 {order}, 0")));
        }
        let ty = scalar(t)?;
        let sign = match ty {
            "i1" | "i8" => "u",
            "f64" => "f",
            _ => "s",
        };
        Ok(self.instruction(format!("{sign}{cmp} {ty} {b}, {a}")))
    }

    // Compare against the saved left operand. If the right side already
    // changed the destination, a skipped update must leave that change intact.
    pub(super) fn conditional_store(
        &mut self,
        t: &Type,
        op: IntegerOp,
        old: &str,
        rhs: &str,
        store: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        let improves = self.improves(t, op, old, rhs)?;
        self.drop_value(t, old);
        let update = self.label();
        let skip = self.label();
        let done = self.label();
        self.branch(&improves, &update, &skip);
        self.block(&update);
        store(self)?;
        self.jump(&done);
        self.block(&skip);
        self.drop_value(t, rhs);
        self.jump(&done);
        self.block(&done);
        Ok(())
    }

    pub(super) fn binary(
        &mut self,
        op: IntegerOp,
        t: &str,
        a: &str,
        b: &str,
        pos: Position,
    ) -> Result<String> {
        use IntegerOp::*;
        if t == "f64" {
            let name = match op {
                Add => "fadd",
                Subtract => "fsub",
                Multiply => "fmul",
                Divide => "fdiv",
                Power => return Ok(self.instruction(format!("call @crumb.math.pow.f64({a}, {b})"))),
                _ => return unsupported("this Float operation"),
            };
            return Ok(self.instruction(format!("{name} f64 {a}, {b}")));
        }
        let overflow_message = if t == "i128" {
            "Int128 overflow"
        } else {
            "integer overflow"
        };
        let simple = match op {
            Add | Subtract if t == "i8" => {
                let code = self.instruction(format!("zext i8 {a} to i64"));
                let name = if matches!(op, Add) { "add" } else { "sub" };
                let sum = self.instruction(format!("{name} i64 {code}, {b}"));
                let bad = self.instruction(format!("ugt i64 {sum}, 127"));
                self.trap(&bad, "character out of ASCII range", pos);
                return Ok(self.instruction(format!("trunc i64 {sum} to i8")));
            }
            Add | Subtract | Multiply => {
                let name = match op {
                    Add => "sadd",
                    Subtract => "ssub",
                    _ => "smul",
                };
                let out = self.fresh();
                let overflow = self.fresh();
                self.emit(format!(
                    "{out}, {overflow} = {name}.with.overflow {t} {a}, {b}"
                ));
                self.trap(&overflow, overflow_message, pos);
                return Ok(out);
            }
            Divide | Remainder => {
                let zero = self.instruction(format!("eq {t} {b}, 0"));
                self.trap(&zero, "division by zero", pos);
                // Crumb truncates toward zero. Rusk rounds toward -infinity.
                let rem = self.instruction(format!("srem {t} {a}, {b}"));
                let nz = self.instruction(format!("ne {t} {rem}, 0"));
                let xor = self.instruction(format!("xor {t} {a}, {b}"));
                let different = self.instruction(format!("slt {t} {xor}, 0"));
                let adjust = self.instruction(format!("and i1 {nz}, {different}"));
                if matches!(op, Remainder) {
                    let delta = self.instruction(format!("select {t} {adjust}, {b}, 0"));
                    return Ok(self.instruction(format!("add {t} {rem}, {delta}")));
                }
                let min = if t == "i64" {
                    i64::MIN as i128
                } else {
                    i128::MIN
                };
                let low = self.instruction(format!("eq {t} {a}, {min}"));
                let minus_one = self.instruction(format!("eq {t} {b}, -1"));
                let overflow = self.instruction(format!("and i1 {low}, {minus_one}"));
                self.trap(&overflow, overflow_message, pos);
                let q = self.instruction(format!("sdiv {t} {a}, {b}"));
                let delta = self.instruction(format!("zext i1 {adjust} to {t}"));
                return Ok(self.instruction(format!("sub {t} {q}, {delta}")));
            }
            BitAnd => "and",
            BitOr => "or",
            BitXor => "xor",
            ShiftLeft | ShiftRight if matches!(t, "i64" | "i128") => {
                let width = if t == "i64" { 64 } else { 128 };
                let neg = self.instruction(format!("slt i64 {b}, 0"));
                let rev = self.instruction(format!("sub i64 0, {b}"));
                let n = self.instruction(format!("select i64 {neg}, {rev}, {b}"));
                let large = self.instruction(format!("uge i64 {n}, {width}"));
                let n = if t == "i128" {
                    self.instruction(format!("zext i64 {n} to i128"))
                } else {
                    n
                };
                let l = self.instruction(format!("shl {t} {a}, {n}"));
                let left = self.instruction(format!("select {t} {large}, 0, {l}"));
                let count = self.instruction(format!("select {t} {large}, {}, {n}", width - 1));
                let right = self.instruction(format!("ashr {t} {a}, {count}"));
                let (normal, reverse) = if matches!(op, ShiftLeft) {
                    (left, right)
                } else {
                    (right, left)
                };
                return Ok(self.instruction(format!("select {t} {neg}, {reverse}, {normal}")));
            }
            Power => return self.power(t, a, b, pos),
            _ => return unsupported("this integer operation"),
        };
        Ok(self.instruction(format!("{simple} {t} {a}, {b}")))
    }

    fn power(&mut self, t: &str, base: &str, exponent: &str, pos: Position) -> Result<String> {
        let negative = self.instruction(format!("slt i64 {exponent}, 0"));
        self.trap(&negative, "negative integer exponent", pos);
        let test = self.label();
        let step = self.label();
        let square = self.label();
        let done = self.label();
        self.jump(&format!("{test}({base}, {exponent}, 1)"));
        let factor = self.fresh();
        let n = self.fresh();
        let acc = self.fresh();
        self.block(&format!("{test}({factor}: {t}, {n}: i64, {acc}: {t})"));
        let zero = self.instruction(format!("eq i64 {n}, 0"));
        self.branch(&zero, &format!("{done}({acc})"), &step);
        self.block(&step);
        let odd = self.instruction(format!("trunc i64 {n} to i1"));
        let multiplier = self.instruction(format!("select {t} {odd}, {factor}, 1"));
        let product = self.binary(IntegerOp::Multiply, t, &acc, &multiplier, pos)?;
        let rest = self.instruction(format!("lshr i64 {n}, 1"));
        // A final, unused square could spuriously overflow.
        let more = self.instruction(format!("ne i64 {rest}, 0"));
        self.branch(&more, &square, &format!("{done}({product})"));
        self.block(&square);
        let squared = self.binary(IntegerOp::Multiply, t, &factor, &factor, pos)?;
        self.jump(&format!("{test}({squared}, {rest}, {product})"));
        let result = self.fresh();
        self.block(&format!("{done}({result}: {t})"));
        Ok(result)
    }
}
