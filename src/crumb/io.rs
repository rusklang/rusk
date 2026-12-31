use super::*;

pub(super) fn quote(bytes: &[u8]) -> String {
    let mut s = String::from("\"");
    for &b in bytes {
        match b {
            b'"' | b'\\' => {
                s.push('\\');
                s.push(b as char);
            }
            32..=126 => s.push(b as char),
            _ => write!(s, "\\x{b:02X}").unwrap(),
        }
    }
    s.push('"');
    s
}

impl Module {
    pub(super) fn finish(mut self, interactive: bool) -> String {
        for (id, trap) in self.errors.iter().enumerate() {
            writeln!(self.text, "fn @report{id}() {{\n^entry:\n    {trap}\n}}").unwrap();
        }
        for (i, data) in self.strings.iter().enumerate() {
            writeln!(
                self.text,
                "const @s{i}: [{} x i8] = {}",
                data.len(),
                quote(data)
            )
            .unwrap();
        }
        if self.sequences {
            self.text.push_str(include_str!("sequence.crumb"));
        }
        if self.contains {
            self.text.push_str(include_str!("contains.crumb"));
        }
        if self.parse_decimal {
            self.text.push_str(include_str!("parse_decimal.crumb"));
        }
        if self.write || self.decimal {
            self.text.push_str(include_str!("decimal.crumb"));
        }
        if self.decimal {
            self.text.push_str(include_str!("decimal_string.crumb"));
        }
        if self.write {
            self.text.push_str(include_str!("write.crumb"));
        }
        if self.read {
            self.text.push_str(include_str!("read.crumb"));
            self.text.push_str(if interactive {
                include_str!("interactive.crumb")
            } else {
                include_str!("buffered.crumb")
            });
        }
        // Allocation failures in the reader must identify the input expression.
        for (id, loc) in self.token_locations.iter().enumerate() {
            let reader = include_str!("token.crumb")
                .replace("@token(", &format!("@token{id}("))
                .replace(r#"loc "<input>", 1, 1"#, loc);
            self.text.push_str(&reader);
        }
        self.text
    }
}

impl FunctionEmitter<'_> {
    fn flush(&mut self) {
        let status = self.instruction("call @crumb.io.flush()");
        let bad = self.instruction(format!("ne i32 {status}, 0"));
        self.emit(format!("trap_if {bad}, \"output failed\""));
    }

    pub(super) fn try_read(&mut self, reader: &Reader, t: &Type, pos: Position) -> Result<String> {
        self.module.read = true;
        if self.program.interactive {
            self.flush();
        }
        let present = self.instruction("call @has_token()");
        let read = self.label();
        let done = self.label();
        self.branch(&present, &read, &format!("{done}(null)"));
        self.block(&read);
        let x = self.read_item(t, reader, pos)?;
        let p = self.some(t, &x, pos)?;
        self.jump(&format!("{done}({p})"));
        let result = self.fresh();
        self.block(&format!("{done}({result}: ptr)"));
        Ok(result)
    }

    pub(super) fn read_item(&mut self, t: &Type, reader: &Reader, pos: Position) -> Result<String> {
        match reader {
            Reader::Float(parser) => {
                let token = self.read_value(t, pos, false)?;
                self.invoke(*parser, pos, vec![token])
            }
            Reader::Token => self.read_value(t, pos, false),
            Reader::Function { id, dimensions: 0 } => self.invoke(*id, pos, vec![]),
            Reader::Tuple(fields) => {
                let ty = self.repr(t)?;
                let mut out = String::from("zero");
                for (i, (child, read)) in fields.iter().enumerate() {
                    self.protect(t, &out);
                    let x = self.read_item(child, read, pos)?;
                    self.snapshots.pop();
                    out = self.instruction(format!("insert {ty} {out}, {i}, {x}"));
                }
                Ok(out)
            }
            _ => unsupported("this reader"),
        }
    }
    pub(super) fn read_value(&mut self, t: &Type, pos: Position, line: bool) -> Result<String> {
        if self.program.interactive {
            self.flush();
        }
        if matches!(
            t,
            Type::Str | Type::Char | Type::Bool | Type::Float | Type::Int128
        ) {
            self.module.read = true;
            self.module.sequences = true;
            let loc = self.location(pos);
            let id = self
                .module
                .token_locations
                .iter()
                .position(|l| l == &loc)
                .unwrap_or_else(|| {
                    self.module.token_locations.push(loc);
                    self.module.token_locations.len() - 1
                });
            let single = *t == Type::Char;
            let s = self.fresh();
            let status = self.fresh();
            self.emit(format!(
                "{s}, {status} = call @token{id}({}, {})",
                u8::from(single),
                u8::from(line)
            ));
            let eof = self.instruction(format!("eq i8 {status}, 1"));
            self.trap(&eof, "unexpected EOF", pos);
            let bad = self.instruction(format!("eq i8 {status}, 2"));
            self.trap(
                &bad,
                if *t == Type::Bool {
                    "invalid boolean input"
                } else if *t == Type::Float {
                    "invalid Float"
                } else if *t == Type::Int128 {
                    "invalid Int128"
                } else if single || line {
                    "non-ASCII input"
                } else {
                    "string input requires ASCII characters"
                },
                pos,
            );
            if *t == Type::Int128 {
                return Ok(self.parse_decimal(&s, true, pos));
            }
            if single {
                let p = self.part(&s, 0);
                let c = self.instruction(format!("load i8, {p}"));
                self.release(&s);
                return Ok(c);
            }
            if *t == Type::Bool {
                let mut accepted = vec![];
                for options in [["Yes", "true", "1"], ["No", "false", "0"]] {
                    let mut hit = String::from("0");
                    for word in options {
                        let p = self.constant_bytes(word.as_bytes());
                        let n = word.len().to_string();
                        let literal = self.make_seq(&p, &n, &n);
                        let order = self.order(&s, &literal, &Type::Str)?;
                        let equal = self.instruction(format!("eq i64 {order}, 0"));
                        hit = self.instruction(format!("or i1 {hit}, {equal}"));
                    }
                    accepted.push(hit);
                }
                self.release(&s);
                let ok = self.instruction(format!("or i1 {}, {}", accepted[0], accepted[1]));
                let bad = self.instruction(format!("not i1 {ok}"));
                self.trap(&bad, "invalid boolean input", pos);
                return Ok(accepted.remove(0));
            }
            return Ok(self.tracked(&s, &Type::Str, pos));
        }
        if *t != Type::Int {
            return unsupported("non-integer input");
        }
        self.module.read = true;
        let x = self.fresh();
        let status = self.fresh();
        self.emit(format!("{x}, {status} = call @read_int()"));
        let errors = [
            "unexpected EOF",
            "invalid integer input",
            "integer input out of range",
        ];
        for (i, msg) in errors.iter().enumerate() {
            let bad = self.instruction(format!("eq i8 {status}, {}", i + 1));
            self.trap(&bad, msg, pos);
        }
        Ok(x)
    }

    pub(super) fn parse_decimal(&mut self, text: &str, wide: bool, pos: Position) -> String {
        self.module.parse_decimal = true;
        self.module.sequences = true;
        let value = self.fresh();
        let status = self.fresh();
        self.emit(format!(
            "{value}, {status} = call @parse_decimal({text}, {})",
            u8::from(wide)
        ));
        self.release(text);
        let (invalid, range) = if wide {
            ("invalid Int128", "Int128 out of range")
        } else {
            (
                "invalid integer conversion",
                "integer conversion out of range",
            )
        };
        let bad = self.instruction(format!("eq i8 {status}, 1"));
        self.trap(&bad, invalid, pos);
        let overflow = self.instruction(format!("eq i8 {status}, 2"));
        self.trap(&overflow, range, pos);
        if wide {
            value
        } else {
            self.instruction(format!("trunc i128 {value} to i64"))
        }
    }

    pub(super) fn narrow(&mut self, x: &str, message: &str, pos: Position) -> String {
        let n = self.instruction(format!("trunc i128 {x} to i64"));
        let wide = self.instruction(format!("sext i64 {n} to i128"));
        let bad = self.instruction(format!("ne i128 {x}, {wide}"));
        self.trap(&bad, message, pos);
        n
    }

    pub(super) fn constant_bytes(&mut self, data: &[u8]) -> String {
        let id = self.module.strings.len();
        self.module.strings.push(data.to_vec());
        self.instruction(format!("globaladdr @s{id}"))
    }
    fn literal(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let base = self.constant_bytes(data);
        self.emit(format!("call @write({base}, {})", data.len()));
    }

    pub(super) fn write(&mut self, values: &[OutputValue], mode: OutputMode) -> Result<()> {
        self.module.write = true;
        for (i, item) in values.iter().enumerate() {
            if i != 0 {
                self.emit("call @byte(32)");
            }
            // The bundled Int128 writer has the same decimal representation
            // as @decimal. Never bypass a user-defined writer.
            if let Some((id, by_ref, pos)) = item.writer
                && (by_ref
                    || !self.program.functions[id.0].track_caller
                    || item.value.ty(self.locals) != Type::Int128)
            {
                let arg = if by_ref {
                    let Value::Local(id, loc) = &item.value else {
                        return unsupported("non-local writer reference");
                    };
                    self.init.read(*id, *loc);
                    format!("%l{}", id.0)
                } else {
                    self.value(&item.value)?
                };
                self.invoke(id, pos, vec![arg])?;
                continue;
            }
            if let Value::Str { bytes, .. } = &item.value {
                self.literal(bytes);
                continue;
            }
            let x = self.value(&item.value)?;
            self.write_value(&item.value.ty(self.locals), &x)?;
        }
        if !matches!(mode, OutputMode::Raw) {
            self.emit("call @byte(10)");
        }
        if matches!(mode, OutputMode::FlushLine) {
            self.flush();
        }
        Ok(())
    }
    fn write_value(&mut self, t: &Type, x: &str) -> Result<()> {
        match t {
            Type::Vector(child) => {
                let owned = self.unique(t, x);
                let x = owned.as_str();
                self.each(x, t, |this, i, item| {
                    let first = this.instruction(format!("eq i64 {i}, 0"));
                    let space = this.label();
                    let output = this.label();
                    this.branch(&first, &output, &space);
                    this.block(&space);
                    this.emit("call @byte(32)");
                    this.jump(&output);
                    this.block(&output);
                    this.write_value(child, item)
                })?;
                self.release(x);
            }
            Type::Str => {
                let p = self.part(x, 0);
                let n = self.part(x, 1);
                let bytes = self.instruction(format!("bitcast i64 {n} to iptr"));
                let nonempty = self.instruction(format!("ne i64 {n}, 0"));
                let write = self.label();
                let done = self.label();
                self.branch(&nonempty, &write, &done);
                self.block(&write);
                self.emit(format!("call @write({p}, {bytes})"));
                self.jump(&done);
                self.block(&done);
                self.release(x);
            }
            Type::Int => {
                let wide = self.instruction(format!("sext i64 {x} to i128"));
                self.emit(format!("call @decimal({wide})"));
            }
            Type::Int128 => self.emit(format!("call @decimal({x})")),
            Type::Char => self.emit(format!("call @byte({x})")),
            Type::Bool => {
                let yes = self.label();
                let no = self.label();
                let done = self.label();
                self.branch(x, &yes, &no);
                self.block(&yes);
                self.literal(b"Yes");
                self.jump(&done);
                self.block(&no);
                self.literal(b"No");
                self.jump(&done);
                self.block(&done);
            }
            _ => return unsupported("this output type"),
        }
        Ok(())
    }
}
