//! A sequence expression produces an owned buffer. A place load borrows its
//! descriptor until the next mutation. Never keep a borrowed data pointer
//! across an expression which can replace or reallocate its owner.
use super::*;

impl FunctionEmitter<'_> {
    pub(super) fn release(&mut self, s: &str) {
        self.emit(format!("call @drop_seq({s})"));
    }

    pub(super) fn cleanup(&mut self) {
        for i in self.owned.clone() {
            let t = &self.locals[i];
            let ty = self.repr(t).expect("validated local");
            let old = self.instruction(format!("load {ty}, %l{i}"));
            self.drop_value(t, &old);
        }
        self.release_temporaries(0);
    }

    pub(super) fn release_temporaries(&mut self, keep: usize) {
        for s in &self.snapshots[keep..] {
            writeln!(self.module.text, "    {s}").unwrap();
        }
    }

    pub(super) fn copy_local(&mut self, id: LocalId) -> Result<String> {
        let x = self.load(id)?;
        let t = &self.locals[id.0];
        Ok(self.copy_value(t, &x))
    }

    pub(super) fn part(&mut self, s: &str, index: u8) -> String {
        self.instruction(format!("extract $Seq {s}, {index}"))
    }

    pub(super) fn length(&mut self, v: &Value) -> Result<String> {
        if let Type::Option(_) = v.ty(self.locals) {
            let p = self.value(v)?;
            let present = self.instruction(format!("ne ptr {p}, null"));
            self.drop_value(&v.ty(self.locals), &p);
            return Ok(self.instruction(format!("zext i1 {present} to i64")));
        }
        if let Value::Local(id, pos) = v {
            self.init.read(*id, *pos);
            let s = self.load(*id)?;
            return Ok(self.part(&s, 1));
        }
        let s = self.value(v)?;
        let n = self.part(&s, 1);
        self.drop_value(&v.ty(self.locals), &s);
        Ok(n)
    }

    pub(super) fn make_seq(&mut self, p: &str, n: &str, cap: &str) -> String {
        self.module.sequences = true;
        self.instruction(format!("make $Seq {p}, {n}, {cap}, null"))
    }

    pub(super) fn tracked(&mut self, s: &str, t: &Type, pos: Position) -> String {
        // An empty null buffer has no storage to share. A growing sequence
        // may already own a counter from before the reallocation.
        let data = self.part(s, 0);
        let old = self.part(s, 3);
        let allocated = self.instruction(format!("ne ptr {data}, null"));
        let missing = self.instruction(format!("eq ptr {old}, null"));
        let needs_counter = self.instruction(format!("and i1 {allocated}, {missing}"));
        let new = self.label();
        let done = self.label();
        self.branch(&needs_counter, &new, &format!("{done}({s})"));
        self.block(&new);
        let kind = if *t == Type::Str { "string" } else { "array" };
        let loc = self.location(pos);
        let refs = self.instruction(format!(
            r#"alloc 8, align 8, on_fail "{kind} allocation failed", {loc}"#
        ));
        self.emit(format!("store i64 1, {refs}"));
        let tracked = self.instruction(format!("insert $Seq {s}, 3, {refs}"));
        self.jump(&format!("{done}({tracked})"));
        let out = self.fresh();
        self.block(&format!("{done}({out}: $Seq)"));
        out
    }

    // Consume the caller's descriptor and return an independently writable one.
    pub(super) fn unique(&mut self, t: &Type, s: &str) -> String {
        let id = self.layout(t);
        self.instruction(format!("call @unique{id}({s})"))
    }

    pub(super) fn writable(&mut self, t: &Type, slot: &str) -> String {
        let s = self.instruction(format!("load $Seq, {slot}"));
        let unique = self.unique(t, &s);
        self.emit(format!("store $Seq {unique}, {slot}"));
        unique
    }

    pub(super) fn check_length(&mut self, n: &str, pos: Position) {
        let negative = self.instruction(format!("slt i64 {n}, 0"));
        self.trap(&negative, "negative array length", pos);
        let large = self.instruction(format!("ugt i64 {n}, {}", i64::MAX / 16));
        self.trap(&large, "array length out of range", pos);
    }

    fn alloc(&mut self, t: &Type, n: &str, pos: Position) -> Result<String> {
        let e = self.element(t)?;
        let count = self.instruction(format!("bitcast i64 {n} to iptr"));
        let kind = if *t == Type::Str { "string" } else { "array" };
        let loc = self.location(pos);
        Ok(self.instruction(format!(
            "calloc {count}, sizeof({e}), align 16, on_fail \"{kind} allocation failed\", {loc}"
        )))
    }

    fn bytes(&mut self, n: &str, e: &str) -> String {
        let count = self.instruction(format!("bitcast i64 {n} to iptr"));
        self.instruction(format!("mul iptr {count}, sizeof({e})"))
    }

    pub(super) fn string(&mut self, data: &[u8], pos: Position) -> Result<String> {
        let n = data.len().to_string();
        let p = self.alloc(&Type::Str, &n, pos)?;
        if !data.is_empty() {
            let base = self.constant_bytes(data);
            self.emit(format!("memcpy {p}, {base}, {n}"));
        }
        let s = self.make_seq(&p, &n, &n);
        Ok(self.tracked(&s, &Type::Str, pos))
    }

    pub(super) fn vector(&mut self, t: &Type, items: &[Value], pos: Position) -> Result<String> {
        let e = self.element(t)?;
        let n = items.len().to_string();
        let p = self.alloc(t, &n, pos)?;
        let s = self.make_seq(&p, &n, &n);
        let s = self.tracked(&s, t, pos);
        self.protect(t, &s);
        for (i, v) in items.iter().enumerate() {
            let x = self.value(v)?;
            let q = self.instruction(format!("indexptr {e}, {p}, {i}"));
            self.emit(format!("store {e} {x}, {q}"));
        }
        self.snapshots.pop();
        Ok(s)
    }

    pub(super) fn fill(
        &mut self,
        t: &Type,
        n: &str,
        repeat: Option<&str>,
        pos: Position,
    ) -> Result<String> {
        self.check_length(n, pos);
        self.fill_rows(t, n, repeat, &[], &Reader::Token, pos)
    }
    pub(super) fn fill_rows(
        &mut self,
        t: &Type,
        n: &str,
        repeat: Option<&str>,
        inner: &[String],
        reader: &Reader,
        pos: Position,
    ) -> Result<String> {
        let e = self.element(t)?;
        let p = self.alloc(t, n, pos)?;
        let test = self.label();
        let body = self.label();
        let done = self.label();
        self.jump(&format!("{test}(0)"));
        let i = self.fresh();
        self.block(&format!("{test}({i}: i64)"));
        let more = self.instruction(format!("ult i64 {i}, {n}"));
        self.branch(&more, &body, &done);
        self.block(&body);
        let x = match repeat {
            Some(x) => self.copy_value(&t.sequence_element().unwrap(), x),
            None => {
                // Only the prefix before i is initialized. A nested reader can
                // fail before this row has been installed in its parent.
                let partial = self.make_seq(&p, &i, n);
                self.protect(t, &partial);
                let child = t.sequence_element().unwrap();
                let value = match reader {
                    Reader::Function { id, dimensions } if *dimensions == inner.len() => {
                        self.invoke(*id, pos, inner.to_vec())?
                    }
                    _ if !inner.is_empty() => {
                        self.fill_rows(&child, &inner[0], None, &inner[1..], reader, pos)?
                    }
                    _ => self.read_item(&child, reader, pos)?,
                };
                self.snapshots.pop();
                value
            }
        };
        let ptr = self.at(&p, &i, &e);
        self.emit(format!("store {e} {x}, {ptr}"));
        let next = self.instruction(format!("add i64 {i}, 1"));
        self.jump(&format!("{test}({next})"));
        self.block(&done);
        let s = self.make_seq(&p, n, n);
        Ok(self.tracked(&s, t, pos))
    }

    pub(super) fn at(&mut self, p: &str, i: &str, e: &str) -> String {
        let index = self.instruction(format!("bitcast i64 {i} to iptr"));
        self.instruction(format!("indexptr {e}, {p}, {index}"))
    }

    pub(super) fn normalize(&mut self, i: &str, n: &str) -> String {
        let negative = self.instruction(format!("slt i64 {i}, 0"));
        let shifted = self.instruction(format!("add i64 {n}, {i}"));
        self.instruction(format!("select i64 {negative}, {shifted}, {i}"))
    }

    pub(super) fn checked_at(
        &mut self,
        t: &Type,
        s: &str,
        i: &str,
        pos: Position,
    ) -> Result<String> {
        let n = self.part(s, 1);
        let bad = self.instruction(format!("uge i64 {i}, {n}"));
        self.trap(
            &bad,
            if *t == Type::Str {
                "string index out of range"
            } else {
                "array index out of range"
            },
            pos,
        );
        let p = self.part(s, 0);
        Ok(self.at(&p, i, &self.element(t)?))
    }

    pub(super) fn indexed(&mut self, v: &Value, index: &Value, pos: Position) -> Result<String> {
        let t = v.ty(self.locals);
        let e = self.element(&t)?;
        let (s, owned) = match v {
            Value::Local(id, loc) if !index.may_write(*id) => {
                self.init.read(*id, *loc);
                (self.load(*id)?, false)
            }
            _ => (self.value(v)?, true),
        };
        if owned {
            self.protect(&t, &s);
        }
        let raw = self.value(index)?;
        let n = self.part(&s, 1);
        let i = self.normalize(&raw, &n);
        let ptr = self.checked_at(&t, &s, &i, pos)?;
        let x = self.instruction(format!("load {e}, {ptr}"));
        let out = self.copy_value(&t.sequence_element().unwrap(), &x);
        if owned {
            self.snapshots.pop();
            self.drop_value(&t, &s);
        }
        Ok(out)
    }

    pub(super) fn push(&mut self, target: &SequenceTarget, v: &Value, pos: Position) -> Result<()> {
        self.init.read(target.root, Some(pos));
        let place = self.place(target.root, &target.path, false)?;
        let e = self.element(&target.ty)?;
        let x = self.value(v)?;
        let mark = self.snapshots.len();
        self.protect(&v.ty(self.locals), &x);
        let slot = self.resolve(&place)?;
        let s = self.writable(&target.ty, &slot);
        let p = self.part(&s, 0);
        let n = self.part(&s, 1);
        let cap = self.part(&s, 2);
        let len = self.instruction(format!("add i64 {n}, 1"));
        self.check_length(&len, pos);
        let full = self.instruction(format!("eq i64 {cap}, {n}"));
        let grow = self.label();
        let join = self.label();
        self.branch(&full, &grow, &format!("{join}({p}, {cap})"));
        self.block(&grow);
        let doubled = self.instruction(format!("add i64 {n}, {len}"));
        let large = self.instruction(format!("ugt i64 {doubled}, {}", i64::MAX / 16));
        let size = self.instruction(format!("select i64 {large}, {len}, {doubled}"));
        let count = self.instruction(format!("bitcast i64 {size} to iptr"));
        let bytes = self.fresh();
        let overflow = self.fresh();
        self.emit(format!(
            "{bytes}, {overflow} = umul.with.overflow iptr {count}, sizeof({e})"
        ));
        self.trap(&overflow, "array length out of range", pos);
        let kind = if target.ty == Type::Str {
            "string"
        } else {
            "array"
        };
        let loc = self.location(pos);
        let new = self.instruction(format!(
            "realloc {p}, {bytes}, align 16, on_fail \"{kind} allocation failed\", {loc}"
        ));
        self.jump(&format!("{join}({new}, {size})"));
        let base = self.fresh();
        let capacity = self.fresh();
        self.block(&format!("{join}({base}: ptr, {capacity}: i64)"));
        let end = self.at(&base, &n, &e);
        self.emit(format!("store {e} {x}, {end}"));
        self.snapshots.truncate(mark);
        let updated = self.instruction(format!("insert $Seq {s}, 0, {base}"));
        let updated = self.instruction(format!("insert $Seq {updated}, 1, {len}"));
        let updated = self.instruction(format!("insert $Seq {updated}, 2, {capacity}"));
        let updated = self.tracked(&updated, &target.ty, pos);
        self.emit(format!("store $Seq {updated}, {slot}"));
        Ok(())
    }

    pub(super) fn pop(&mut self, target: &SequenceTarget, pos: Position) -> Result<String> {
        self.init.read(target.root, Some(pos));
        let place = self.place(target.root, &target.path, false)?;
        let e = self.element(&target.ty)?;
        let slot = self.resolve(&place)?;
        let s = self.writable(&target.ty, &slot);
        let p = self.part(&s, 0);
        let n = self.part(&s, 1);
        let empty = self.instruction(format!("eq i64 {n}, 0"));
        self.trap(&empty, "pop from empty array", pos);
        let last = self.instruction(format!("sub i64 {n}, 1"));
        let ptr = self.at(&p, &last, &e);
        let x = self.instruction(format!("load {e}, {ptr}"));
        let updated = self.instruction(format!("insert $Seq {s}, 1, {last}"));
        self.emit(format!("store $Seq {updated}, {slot}"));
        Ok(x)
    }

    pub(super) fn concat(&mut self, t: &Type, a: &str, b: &str, pos: Position) -> Result<String> {
        let e = self.element(t)?;
        let left_owned = self.unique(t, a);
        let right_owned = self.unique(t, b);
        let (a, b) = (left_owned.as_str(), right_owned.as_str());
        let an = self.part(a, 1);
        let bn = self.part(b, 1);
        let n = self.instruction(format!("add i64 {an}, {bn}"));
        self.check_length(&n, pos);
        let dst = self.alloc(t, &n, pos)?;
        let left = self.part(a, 0);
        let right = self.part(b, 0);
        let size_a = self.bytes(&an, &e);
        let size_b = self.bytes(&bn, &e);
        self.emit(format!("memcpy {dst}, {left}, {size_a}"));
        let tail = self.instruction(format!("ptradd {dst}, {size_a}"));
        self.emit(format!("memcpy {tail}, {right}, {size_b}"));
        self.release(a);
        self.release(b);
        let out = self.make_seq(&dst, &n, &n);
        Ok(self.tracked(&out, t, pos))
    }

    pub(super) fn each(
        &mut self,
        s: &str,
        t: &Type,
        mut body: impl FnMut(&mut Self, &str, &str) -> Result<()>,
    ) -> Result<()> {
        let e = self.element(t)?;
        let p = self.part(s, 0);
        let n = self.part(s, 1);
        let test = self.label();
        let run = self.label();
        let done = self.label();
        self.jump(&format!("{test}(0)"));
        let i = self.fresh();
        self.block(&format!("{test}({i}: i64)"));
        let more = self.instruction(format!("ult i64 {i}, {n}"));
        self.branch(&more, &run, &done);
        self.block(&run);
        let ptr = self.at(&p, &i, &e);
        let x = self.instruction(format!("load {e}, {ptr}"));
        body(self, &i, &x)?;
        let next = self.instruction(format!("add i64 {i}, 1"));
        self.jump(&format!("{test}({next})"));
        self.block(&done);
        Ok(())
    }

    // Return a negative, zero or positive value. Compare elements using their numeric type, never
    // bytes of the host representation (signed integers, little endian).
    pub(super) fn order(&mut self, a: &str, b: &str, t: &Type) -> Result<String> {
        let child = t
            .sequence_element()
            .ok_or("expected a sequence comparison")?;
        let e = self.repr(&child)?;
        let pa = self.part(a, 0);
        let pb = self.part(b, 0);
        let na = self.part(a, 1);
        let nb = self.part(b, 1);
        let shorter = self.instruction(format!("ult i64 {na}, {nb}"));
        let n = self.instruction(format!("select i64 {shorter}, {na}, {nb}"));
        let test = self.label();
        let run = self.label();
        let different = self.label();
        let prefix = self.label();
        let done = self.label();
        self.jump(&format!("{test}(0)"));
        let i = self.fresh();
        self.block(&format!("{test}({i}: i64)"));
        let more = self.instruction(format!("ult i64 {i}, {n}"));
        self.branch(&more, &run, &prefix);
        self.block(&run);
        let p = self.at(&pa, &i, &e);
        let q = self.at(&pb, &i, &e);
        let x = self.instruction(format!("load {e}, {p}"));
        let y = self.instruction(format!("load {e}, {q}"));
        let sign = if child.sequence_element().is_some() {
            self.order(&x, &y, &child)?
        } else if child == Type::Float {
            // As in Rusk's sequence order, keep scanning when neither
            // comparison holds, including unordered element pairs.
            let less = self.instruction(format!("flt f64 {x}, {y}"));
            let greater = self.instruction(format!("fgt f64 {x}, {y}"));
            let positive = self.instruction(format!("zext i1 {greater} to i64"));
            self.instruction(format!("select i64 {less}, -1, {positive}"))
        } else {
            scalar(&child)?;
            let cmp = if matches!(e.as_str(), "i8" | "i1") {
                "ult"
            } else {
                "slt"
            };
            let less = self.instruction(format!("{cmp} {e} {x}, {y}"));
            let equal = self.instruction(format!("eq {e} {x}, {y}"));
            let sign = self.instruction(format!("select i64 {less}, -1, 1"));
            self.instruction(format!("select i64 {equal}, 0, {sign}"))
        };
        let equal = self.instruction(format!("eq i64 {sign}, 0"));
        let next = self.instruction(format!("add i64 {i}, 1"));
        self.branch(&equal, &format!("{test}({next})"), &different);
        self.block(&different);
        self.jump(&format!("{done}({sign})"));
        self.block(&prefix);
        let diff = self.instruction(format!("sub i64 {na}, {nb}"));
        self.jump(&format!("{done}({diff})"));
        let out = self.fresh();
        self.block(&format!("{done}({out}: i64)"));
        Ok(out)
    }
}
