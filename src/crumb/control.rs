use super::*;

impl FunctionEmitter<'_> {
    // Keep short-circuit assignments on the edges where they execute.
    pub(super) fn condition(&mut self, v: &Value, yes: &str, no: &str) -> Result<()> {
        if let Value::If {
            condition,
            then_value,
            else_value,
            ..
        } = v
        {
            let a = self.label();
            let b = self.label();
            self.condition(condition, &a, &b)?;
            self.block(&a);
            self.condition(then_value, yes, no)?;
            self.block(&b);
            self.condition(else_value, yes, no)?;
        } else {
            let test = self.value(v)?;
            self.branch(&test, yes, no);
        }
        Ok(())
    }

    // True when the last block still needs a terminator.
    pub(super) fn statements(&mut self, body: &[Statement]) -> Result<bool> {
        use Statement::*;
        for s in body {
            match s {
                Match(m) => {
                    if !self.match_statement(m)? {
                        return Ok(false);
                    }
                }
                Assign { destination, value } => {
                    let x = self.value(value)?;
                    self.store(*destination, &x)?;
                }
                Update {
                    destination,
                    op,
                    value,
                    position,
                } => {
                    self.init.read(*destination, Some(*position));
                    let t = &self.locals[destination.0];
                    if matches!(op, IntegerOp::Minimum | IntegerOp::Maximum) {
                        let a = self.copy_local(*destination)?;
                        let b = self.following(t, &a, value)?;
                        self.conditional_store(t, *op, &a, &b, |this| {
                            this.store(*destination, &b)
                        })?;
                        continue;
                    }
                    if t.sequence_element().is_some() && matches!(op, IntegerOp::Add) {
                        let a = self.copy_local(*destination)?;
                        let b = self.following(t, &a, value)?;
                        let x = self.concat(t, &a, &b, *position)?;
                        self.store(*destination, &x)?;
                        continue;
                    }
                    let a = self.load(*destination)?;
                    let b = self.value(value)?;
                    let x =
                        self.binary(*op, scalar(&self.locals[destination.0])?, &a, &b, *position)?;
                    self.store(*destination, &x)?;
                }
                Push {
                    vector,
                    value,
                    position,
                } => self.push(vector, value, *position)?,
                SetIndex {
                    vector,
                    indices,
                    compound,
                    value,
                    result,
                    position,
                } => {
                    self.init.read(*vector, Some(*position));
                    self.set_index(*vector, indices, *compound, value, *result)?
                }
                ReadVector {
                    reader,
                    destination,
                    lengths,
                    position,
                } => {
                    let dims = lengths
                        .iter()
                        .map(|v| self.value(v))
                        .collect::<Result<Vec<_>>>()?;
                    for n in &dims {
                        self.check_length(n, *position);
                    }
                    let Some((n, inner)) = dims.split_first() else {
                        return unsupported("missing array dimensions");
                    };
                    let s = self.fill_rows(
                        &self.locals[destination.0],
                        n,
                        None,
                        inner,
                        reader,
                        *position,
                    )?;
                    self.store(*destination, &s)?;
                }
                ReadScalar {
                    reader,
                    destination,
                    position,
                } => {
                    let x = self.read_item(&self.locals[destination.0], reader, *position)?;
                    self.store(*destination, &x)?;
                }
                Write(values, mode) => self.write(values, *mode)?,
                Assert(v, pos, message) => {
                    let cond = self.value(v)?;
                    let bad = self.instruction(format!("not i1 {cond}"));
                    self.trap(&bad, message, *pos);
                }
                Return(value, _) => {
                    if let Some(v) = value {
                        let x = self.value(v)?;
                        if self.main {
                            return unsupported("top-level return values");
                        }
                        self.cleanup();
                        self.emit(format!("ret {x}, null"));
                    } else {
                        self.cleanup();
                        self.emit(if self.main { "ret 0" } else { "ret null" });
                    }
                    return Ok(false);
                }
                Call(call) => {
                    let x = self.call(call)?;
                    if let Some(t) = &self.program.functions[call.function.0].result {
                        self.drop_value(t, &x);
                    }
                }
                Discard(v) => {
                    self.discard(v)?;
                }
                If {
                    condition,
                    then_block,
                    else_block,
                } => {
                    let yes = self.label();
                    let no = self.label();
                    let done = self.label();
                    self.condition(condition, &yes, &no)?;
                    self.block(&yes);
                    let a = self.statements(then_block)?;
                    if a {
                        self.jump(&done);
                    }
                    self.block(&no);
                    let b = self.statements(else_block)?;
                    if b {
                        self.jump(&done);
                    }
                    if !a && !b {
                        return Ok(false);
                    }
                    self.block(&done);
                }
                While {
                    test_after_body,
                    condition,
                    body,
                    else_block,
                } => {
                    self.conditional_loop(*test_after_body, condition, None, body, else_block)?;
                }
                For {
                    destination,
                    source: ForSource::Cursor(cursor),
                    body,
                    else_block,
                } => {
                    let initial = self.value(&cursor.initial)?;
                    self.store(cursor.local, &initial)?;
                    self.conditional_loop(
                        false,
                        &cursor.condition,
                        Some((*destination, &cursor.next)),
                        body,
                        else_block,
                    )?;
                }
                For {
                    destination,
                    source: ForSource::Sequence(value),
                    body,
                    else_block,
                } => {
                    let t = value.ty(self.locals);
                    let s = self.value(value)?;
                    let exit = self.label();
                    self.protect(&t, &s);
                    self.each(&s, &t, |this, _, x| {
                        let item = this.copy_value(&this.locals[destination.0], x);
                        this.store(*destination, &item)?;
                        let advance = this.label();
                        this.loop_body(body, &advance, &exit)?;
                        this.block(&advance);
                        Ok(())
                    })?;
                    self.snapshots.pop();
                    self.drop_value(&t, &s);
                    let done = self.label();
                    if self.statements(else_block)? {
                        self.jump(&done);
                    }
                    self.block(&exit);
                    self.drop_value(&t, &s);
                    self.jump(&done);
                    self.block(&done);
                }
                For {
                    destination,
                    source:
                        ForSource::Range {
                            start,
                            end,
                            step,
                            reverse,
                        },
                    body,
                    else_block,
                } => {
                    let lo = self.value(start)?;
                    let hi = self.value(end)?;
                    let stride = if let Some((step, pos)) = step {
                        let n = self.value(step)?;
                        let bad = self.instruction(format!("sle i64 {n}, 0"));
                        self.trap(&bad, "step_by requires a positive step", *pos);
                        n
                    } else {
                        "1".into()
                    };
                    // Compute trip count in i128 even for MIN..MAX. A body
                    // assignment to the loop variable never changes the cursor.
                    let base = self.instruction(format!("sext i64 {lo} to i128"));
                    let end = self.instruction(format!("sext i64 {hi} to i128"));
                    let step = self.instruction(format!("sext i64 {stride} to i128"));
                    let span = self.instruction(format!("sub i128 {end}, {base}"));
                    let offset = self.instruction(format!("sub i128 {step}, 1"));
                    let rounded = self.instruction(format!("add i128 {span}, {offset}"));
                    let count = self.instruction(format!("sdiv i128 {rounded}, {step}"));
                    let test = self.label();
                    let run = self.label();
                    let advance = self.label();
                    let natural = self.label();
                    let done = self.label();
                    self.jump(&format!("{test}(0)"));
                    let i = self.fresh();
                    self.block(&format!("{test}({i}: i128)"));
                    let more = self.instruction(format!("slt i128 {i}, {count}"));
                    self.branch(&more, &run, &natural);
                    self.block(&run);
                    let index = if *reverse {
                        let remaining = self.instruction(format!("sub i128 {count}, {i}"));
                        self.instruction(format!("sub i128 {remaining}, 1"))
                    } else {
                        i.clone()
                    };
                    let delta = self.instruction(format!("mul i128 {index}, {step}"));
                    let item = self.instruction(format!("add i128 {base}, {delta}"));
                    let item = self.instruction(format!("trunc i128 {item} to i64"));
                    self.store(*destination, &item)?;
                    self.loop_body(body, &advance, &done)?;
                    self.block(&advance);
                    let next = self.instruction(format!("add i128 {i}, 1"));
                    self.jump(&format!("{test}({next})"));
                    self.block(&natural);
                    self.finish_loop(else_block, &done)?;
                }
                Break(depth) | Continue(depth) => {
                    let Some((advance, done, keep)) = self.loops.iter().rev().nth(*depth).cloned()
                    else {
                        return unsupported("this loop target");
                    };
                    self.release_temporaries(keep);
                    self.jump(if matches!(s, Break(_)) {
                        &done
                    } else {
                        &advance
                    });
                    return Ok(false);
                }
                Uninitialized {
                    local,
                    name,
                    position,
                } => self.init.declare(*local, name, *position),
                PendingIndex(_) => return unsupported("an unresolved index"),
            }
        }
        Ok(true)
    }

    fn conditional_loop(
        &mut self,
        test_after_body: bool,
        condition: &Value,
        item: Option<(LocalId, &Value)>,
        body: &[Statement],
        else_block: &[Statement],
    ) -> Result<()> {
        let test = self.label();
        let run = self.label();
        let natural = self.label();
        let done = self.label();
        self.jump(if test_after_body { &run } else { &test });
        self.block(&test);
        let advance = if test_after_body { &run } else { &test };
        self.loops
            .push((advance.clone(), done.clone(), self.snapshots.len()));
        self.condition(condition, &run, &natural)?;
        self.loops.pop();
        self.block(&run);
        if let Some((destination, next)) = item {
            let value = self.value(next)?;
            self.store(destination, &value)?;
        }
        self.loop_body(body, &test, &done)?;
        self.block(&natural);
        self.finish_loop(else_block, &done)
    }

    fn loop_body(&mut self, body: &[Statement], advance: &str, done: &str) -> Result<()> {
        self.loops
            .push((advance.into(), done.into(), self.snapshots.len()));
        if self.statements(body)? {
            self.jump(advance);
        }
        self.loops.pop();
        Ok(())
    }
    fn finish_loop(&mut self, body: &[Statement], done: &str) -> Result<()> {
        if self.statements(body)? {
            self.jump(done);
        }
        self.block(done);
        Ok(())
    }
}
