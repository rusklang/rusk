//! Direct lowering of checked Rusk HIR to a standalone Crumb module.
mod aggregate;
mod arithmetic;
mod control;
mod initialization;
mod io;
mod patterns;
mod place;
mod sequence;
use aggregate::aggregate;

use crate::{
    hir::*,
    source::{Position, SourceFiles},
};
use std::fmt::Write;

type Result<T> = std::result::Result<T, String>;

fn unsupported<T>(feature: &str) -> Result<T> {
    Err(format!("Crumb output does not yet support {feature}"))
}

fn scalar(t: &Type) -> Result<&'static str> {
    match t {
        Type::Int | Type::Enum(_) => Ok("i64"),
        Type::Int128 => Ok("i128"),
        Type::Float => Ok("f64"),
        Type::Bool | Type::Unit | Type::Function(_) => Ok("i1"),
        Type::Char => Ok("i8"),
        _ => unsupported(&format!("local or result type {t:?}")),
    }
}

#[derive(Default)]
struct Module {
    layouts: std::cell::RefCell<aggregate::Layouts>,
    text: String,
    functions: std::collections::HashMap<(FunctionId, Option<Position>), usize>,
    pending: Vec<(FunctionId, Option<Position>)>,
    token_locations: Vec<String>,
    errors: Vec<String>,
    sequences: bool,
    contains: bool,
    read: bool,
    write: bool,
    decimal: bool,
    parse_decimal: bool,
    strings: Vec<Vec<u8>>,
}

pub(crate) fn generate(program: &Program, sources: &SourceFiles) -> Result<String> {
    let mut module = Module::default();
    FunctionEmitter::new(&mut module, program, sources, &program.locals).function(
        "main",
        &[],
        None,
        &program.statements,
    )?;
    // Crumb loc is static. Emit a separate instance per originating call site
    // for library functions which must report their caller's position.
    let mut index = 0;
    while let Some(&(id, caller)) = module.pending.get(index) {
        let f = &program.functions[id.0];
        let mut emitter = FunctionEmitter::new(&mut module, program, sources, &f.locals);
        emitter.caller = caller;
        emitter.function(
            &format!("f{index}"),
            &f.ref_parameters,
            f.result.as_ref(),
            &f.statements,
        )?;
        index += 1;
    }
    FunctionEmitter::new(&mut module, program, sources, &[]).helpers()?;
    Ok(module.finish(program.interactive))
}

struct FunctionEmitter<'a> {
    module: &'a mut Module,
    program: &'a Program,
    sources: &'a SourceFiles,
    locals: &'a [Type],
    init: initialization::Initialization,
    next: usize,
    loops: Vec<(String, String, usize)>,
    owned: Vec<usize>,
    snapshots: Vec<String>,
    main: bool,
    propagates_error: bool,
    caller: Option<Position>,
}

impl<'a> FunctionEmitter<'a> {
    fn new(
        module: &'a mut Module,
        program: &'a Program,
        sources: &'a SourceFiles,
        locals: &'a [Type],
    ) -> Self {
        Self {
            module,
            program,
            sources,
            locals,
            init: Default::default(),
            next: 0,
            loops: vec![],
            owned: vec![],
            snapshots: vec![],
            main: false,
            propagates_error: false,
            caller: None,
        }
    }

    fn function(
        &mut self,
        name: &str,
        refs: &[bool],
        result: Option<&Type>,
        body: &[Statement],
    ) -> Result<()> {
        self.main = name == "main";
        let mut params = vec![];
        for (i, &by_ref) in refs.iter().enumerate() {
            params.push(if by_ref {
                format!("%l{i}: ptr")
            } else {
                format!("%a{i}: {}", self.repr(&self.locals[i])?)
            });
        }
        let ret = if self.main {
            " -> i32".into()
        } else if let Some(t) = result {
            format!(" -> ({}, ptr)", self.repr(t)?)
        } else {
            " -> ptr".into()
        };
        writeln!(
            self.module.text,
            "fn @{name}({}){ret} {{\n^entry:",
            params.join(", ")
        )
        .unwrap();
        // Each mutable binding has stable storage, including across backedges
        // and ref calls. Expression results are immutable SSA values.
        for (i, t) in self.locals.iter().enumerate() {
            let ty = self.repr(t)?;
            if ty == "$Seq" {
                self.module.sequences = true;
            }
            if refs.get(i) == Some(&true) {
                continue;
            }
            self.emit(format!("%l{i} = alloca {ty}"));
            if aggregate(t) {
                self.owned.push(i);
                if i >= refs.len() {
                    self.emit(format!("store {ty} zero, %l{i}"));
                }
            }
            if i < refs.len() {
                self.emit(format!("store {ty} %a{i}, %l{i}"));
            }
        }
        if self.statements(body)? {
            self.cleanup();
            self.emit(if self.main {
                "ret 0"
            } else if result.is_some() {
                "unreachable"
            } else {
                "ret null"
            });
        }
        if self.propagates_error {
            // A non-null result points to a zero-argument diagnostic function.
            // Release only this frame's locals here. The failing edge already
            // released its temporaries, which can differ between call sites.
            self.block("^error(%report: ptr)");
            self.cleanup();
            if self.main {
                self.emit("call_indirect () %report()");
                self.emit("unreachable");
            } else if result.is_some() {
                self.emit("ret zero, %report");
            } else {
                self.emit("ret %report");
            }
        }
        self.init.validate(self.sources)?;
        self.module.text.push_str("}\n\n");
        Ok(())
    }

    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("%v{}", self.next)
    }
    fn label(&mut self) -> String {
        self.next += 1;
        format!("^b{}", self.next)
    }
    fn jump(&mut self, target: &str) {
        self.init.edge(target);
        self.emit(format!("br {target}"));
    }
    fn branch(&mut self, test: &str, yes: &str, no: &str) {
        if test != "0" {
            self.init.edge(yes);
        }
        if test != "1" {
            self.init.edge(no);
        }
        self.emit(format!("br_if {test}, {yes}, {no}"));
    }
    fn block(&mut self, label: &str) {
        self.init.start(label);
        writeln!(self.module.text, "{label}:").unwrap();
    }
    fn emit(&mut self, line: impl std::fmt::Display) {
        writeln!(self.module.text, "    {line}").unwrap();
    }
    fn instruction(&mut self, line: impl std::fmt::Display) -> String {
        let v = self.fresh();
        self.emit(format!("{v} = {line}"));
        v
    }
    fn location(&self, pos: Position) -> String {
        let pos = self.caller.unwrap_or(pos);
        let path = self.sources.path(pos.file).to_string_lossy();
        format!(
            "loc {}, {}, {}",
            io::quote(path.as_bytes()),
            pos.line,
            pos.column
        )
    }
    fn propagate(&mut self, bad: &str, report: &str) {
        self.propagates_error = true;
        let ok = self.label();
        let error = format!("^error({report})");
        if self.snapshots.is_empty() {
            self.branch(bad, &error, &ok);
        } else {
            let fail = self.label();
            self.branch(bad, &fail, &ok);
            self.block(&fail);
            self.release_temporaries(0);
            self.jump(&error);
        }
        self.block(&ok);
    }

    fn trap(&mut self, cond: &str, message: &str, pos: Position) {
        let message = io::quote(message.as_bytes());
        let loc = self.location(pos);
        if self.main && self.owned.is_empty() && self.snapshots.is_empty() {
            self.emit(format!("trap_if {cond}, {message}, {loc}"));
            return;
        }
        let id = self.module.errors.len();
        self.module.errors.push(format!("trap {message}, {loc}"));
        let report = self.instruction(format!("funcaddr @report{id}"));
        self.propagate(cond, &report);
    }

    fn store(&mut self, id: LocalId, v: &str) -> Result<()> {
        self.init.write(id);
        if aggregate(&self.locals[id.0]) {
            let old = self.load(id)?;
            self.drop_value(&self.locals[id.0], &old);
        }
        self.emit(format!(
            "store {} {v}, %l{}",
            self.repr(&self.locals[id.0])?,
            id.0
        ));
        Ok(())
    }
    fn load(&mut self, id: LocalId) -> Result<String> {
        Ok(self.instruction(format!(
            "load {}, %l{}",
            self.repr(&self.locals[id.0])?,
            id.0
        )))
    }

    fn call(&mut self, call: &Call) -> Result<String> {
        if let Some(receiver) = &call.receiver {
            self.discard(receiver)?;
        }
        let mut args = vec![];
        let mark = self.snapshots.len();
        for arg in &call.arguments {
            args.push(match arg {
                Argument::Value(v) => {
                    let x = self.value(v)?;
                    self.protect(&v.ty(self.locals), &x);
                    x
                }
                Argument::Ref(id) => {
                    self.init.read(*id, Some(call.position));
                    format!("%l{}", id.0)
                }
                Argument::FieldRef { root, index, .. } => {
                    self.init.read(*root, Some(call.position));
                    let ty = self.repr(&self.locals[root.0])?;
                    self.instruction(format!("fieldptr {ty}, %l{}, {index}", root.0))
                }
            });
        }
        self.snapshots.truncate(mark);
        self.invoke(call.function, call.position, args)
    }
    fn invoke(
        &mut self,
        function: FunctionId,
        position: Position,
        args: Vec<String>,
    ) -> Result<String> {
        let f = &self.program.functions[function.0];
        let caller = f.track_caller.then_some(self.caller.unwrap_or(position));
        let key = (function, caller);
        let id = *self.module.functions.entry(key).or_insert_with(|| {
            let id = self.module.pending.len();
            self.module.pending.push(key);
            id
        });
        let line = format!("call @f{id}({})", args.join(", "));
        let error = self.fresh();
        let result = if f.result.is_some() {
            let value = self.fresh();
            self.emit(format!("{value}, {error} = {line}"));
            value
        } else {
            self.emit(format!("{error} = {line}"));
            String::new()
        };
        let bad = self.instruction(format!("ne ptr {error}, null"));
        self.propagate(&bad, &error);
        Ok(result)
    }

    fn discard(&mut self, v: &Value) -> Result<()> {
        let x = self.value(v)?;
        self.drop_value(&v.ty(self.locals), &x);
        Ok(())
    }
    // Keep the already evaluated operand alive on the normal path and
    // reclaim it if the next expression returns or exits an outer loop.
    fn following(&mut self, t: &Type, owned: &str, v: &Value) -> Result<String> {
        if !aggregate(t) {
            return self.value(v);
        }
        self.protect(t, owned);
        let x = self.value(v)?;
        self.snapshots.pop();
        Ok(x)
    }
    fn value(&mut self, v: &Value) -> Result<String> {
        Ok(match v {
            Value::Constant(_) => return unsupported("an unresolved constant"),
            Value::Unreachable(_) => {
                self.emit("unreachable");
                let dead = self.label();
                self.block(&dead);
                "zero".into()
            }
            // HIR has already resolved the callee. A function family has
            // no runtime data. Capturing closures use aggregate storage.
            Value::Unit | Value::Function(_) => "0".into(),
            Value::Matches { subject, pattern } => self.matches(subject, pattern)?,
            Value::Match { branches, result } => self.match_value(branches, result)?,
            Value::Variant { index, .. } => index.to_string(),
            Value::Optional {
                element,
                value,
                position,
            } => match value {
                Some(v) => {
                    let x = self.value(v)?;
                    self.some(element, &x, *position)?
                }
                None => "null".into(),
            },
            Value::Unwrap {
                option,
                element,
                position,
            } => {
                let p = self.value(option)?;
                let empty = self.instruction(format!("eq ptr {p}, null"));
                self.trap(&empty, "absent Option value", *position);
                let x = self.instruction(format!("load {}, {p}", self.repr(element)?));
                // The box may be shared. Acquire the result before releasing it.
                let result = self.copy_value(element, &x);
                self.drop_value(&option.ty(self.locals), &p);
                result
            }
            Value::ReadLine(pos) => self.read_value(&Type::Str, *pos, true)?,
            Value::TryRead {
                reader,
                element,
                position,
            } => self.try_read(reader, element, *position)?,
            Value::Float(x) => format!("0x{:016X}", x.to_bits()),
            Value::FloatBits { value, result } => {
                let x = self.value(value)?;
                let from = scalar(&value.ty(self.locals))?;
                self.instruction(format!("bitcast {from} {x} to {}", scalar(result)?))
            }
            Value::Overflowing {
                op,
                left,
                right,
                result,
            } => {
                use crate::types::CheckedOp;
                let name = match op {
                    CheckedOp::Add => "sadd",
                    CheckedOp::Subtract => "ssub",
                    CheckedOp::Multiply => "smul",
                };
                let ty = scalar(&left.ty(self.locals))?;
                let a = self.value(left)?;
                let b = self.value(right)?;
                let x = self.fresh();
                let flag = self.fresh();
                self.emit(format!("{x}, {flag} = {name}.with.overflow {ty} {a}, {b}"));
                self.instruction(format!("make {} {x}, {flag}", self.repr(result)?))
            }
            Value::Int(n) => n.to_string(),
            Value::Int128(n) => n.to_string(),
            Value::Bool(b) => u8::from(*b).to_string(),
            Value::Char(c) => c.to_string(),
            Value::Record { ty, fields } => self.record(ty, fields)?,
            Value::Field {
                receiver,
                index,
                ty,
            } => self.field(receiver, *index, ty)?,
            Value::Local(id, pos) => {
                self.init.read(*id, *pos);
                self.copy_local(*id)?
            }
            Value::Str { bytes, position } => self.string(bytes, *position)?,
            Value::Vector {
                ty,
                elements,
                position,
                ..
            } => self.vector(ty, elements, *position)?,
            Value::RepeatVector {
                ty,
                value,
                length,
                position,
            } => {
                let v = self.value(value)?;
                let child = value.ty(self.locals);
                let mark = self.snapshots.len();
                self.protect(&child, &v);
                let n = self.value(length)?;
                let s = self.fill(ty, &n, Some(&v), *position)?;
                self.snapshots.truncate(mark);
                self.drop_value(&child, &v);
                s
            }
            Value::Contains { sequence, needle } => {
                self.module.sequences = true;
                self.module.contains = true;
                let text = self.value(sequence)?;
                let key = self.following(&Type::Str, &text, needle)?;
                let ty = needle.ty(self.locals);
                let name = if ty == Type::Char {
                    "contains_char"
                } else {
                    "contains"
                };
                let result = self.instruction(format!("call @{name}({text}, {key})"));
                self.drop_value(&ty, &key);
                self.release(&text);
                result
            }
            Value::Length(v) => self.length(v)?,
            Value::Index {
                vector,
                index,
                position,
                ..
            } => self.indexed(vector, index, *position)?,
            Value::NormalizedIndex { index, length } => {
                let raw = self.value(index)?;
                let n = self.value(length)?;
                let i = self.normalize(&raw, &n);
                let bad = self.instruction(format!("slt i64 {i}, 0"));
                self.instruction(format!("select i64 {bad}, {}, {i}", i64::MAX))
            }
            Value::Pop { vector, position } => self.pop(vector, *position)?,
            Value::Call { call, .. } => self.call(call)?,
            Value::WithLocal { local, value, body } => {
                let x = self.value(value)?;
                self.store(*local, &x)?;
                self.value(body)?
            }
            Value::Block { statements, tail } => {
                if !self.statements(statements)? {
                    // Keep emission of the surrounding expression in an
                    // unreachable block after return, break or continue.
                    let dead = self.label();
                    self.block(&dead);
                    return Ok("zero".into());
                }
                self.value(tail)?
            }
            Value::CountBits(op, value) => {
                use crate::types::BitCount::*;
                let x = self.value(value)?;
                let name = match op {
                    Ones => "popcount",
                    TrailingZeros => "ctz",
                    LeadingZeros => "clz",
                };
                let ty = scalar(&value.ty(self.locals))?;
                let n = self.instruction(format!("{name} {ty} {x}"));
                if ty == "i128" {
                    self.instruction(format!("trunc i128 {n} to i64"))
                } else {
                    n
                }
            }
            Value::Convert {
                value,
                result,
                position,
            } => {
                let x = self.value(value)?;
                let source = value.ty(self.locals);
                match (&source, result) {
                    (Type::Str, Type::Str) => return Ok(x),
                    (Type::Vector(elem), Type::Str) if **elem == Type::Char => return Ok(x),
                    (Type::Str, Type::Char) => {
                        let n = self.part(&x, 1);
                        let bad = self.instruction(format!("ne i64 {n}, 1"));
                        self.trap(
                            &bad,
                            "Char conversion requires one ASCII character",
                            *position,
                        );
                        let p = self.part(&x, 0);
                        let byte = self.instruction(format!("load i8, {p}"));
                        self.release(&x);
                        return Ok(byte);
                    }
                    (Type::Str, Type::Int | Type::Int128) => {
                        return Ok(self.parse_decimal(&x, *result == Type::Int128, *position));
                    }
                    (Type::Int, Type::Str) => {
                        self.module.decimal = true;
                        self.module.sequences = true;
                        let wide = self.instruction(format!("sext i64 {x} to i128"));
                        return Ok(self.instruction(format!("call @decimal_string({wide})")));
                    }
                    (Type::Char, Type::Str) => {
                        let s = self.fill(result, "1", Some(&x), *position)?;
                        return Ok(s);
                    }
                    _ => {}
                }
                let from = scalar(&source)?;
                let to = scalar(result)?;
                match (from, to) {
                    _ if from == to => x,
                    ("i64" | "i128", "f64") => {
                        self.instruction(format!("sitofp {from} {x} to f64"))
                    }
                    ("f64", "i64" | "i128") => {
                        // Crumb saturates. Rusk rejects NaN and out-of-range conversions.
                        let limit = if to == "i64" {
                            2_f64.powi(63)
                        } else {
                            2_f64.powi(127)
                        };
                        let lo =
                            self.instruction(format!("fge f64 {x}, 0x{:016X}", (-limit).to_bits()));
                        let hi =
                            self.instruction(format!("flt f64 {x}, 0x{:016X}", limit.to_bits()));
                        let ok = self.instruction(format!("and i1 {lo}, {hi}"));
                        let bad = self.instruction(format!("not i1 {ok}"));
                        self.trap(
                            &bad,
                            &format!("Float cannot be converted to {result:?}"),
                            *position,
                        );
                        self.instruction(format!("fptosi f64 {x} to {to}"))
                    }
                    ("i64", "i128") => self.instruction(format!("sext i64 {x} to i128")),
                    ("i128", "i64") => self.narrow(&x, "integer overflow", *position),
                    ("i1", "i8") | ("i1" | "i8", "i64" | "i128") => {
                        self.instruction(format!("zext {from} {x} to {to}"))
                    }
                    ("i64", "i8") => {
                        let bad = self.instruction(format!("ugt i64 {x}, 127"));
                        self.trap(&bad, "character out of ASCII range", *position);
                        self.instruction(format!("trunc i64 {x} to i8"))
                    }
                    _ => return unsupported("this scalar conversion"),
                }
            }
            Value::Binary {
                op,
                left,
                right,
                result,
                position,
            } => {
                let a = self.value(left)?;
                let b = if result.sequence_element().is_some() {
                    self.following(result, &a, right)?
                } else {
                    self.value(right)?
                };
                if left.ty(self.locals) == Type::Char
                    && right.ty(self.locals) == Type::Char
                    && matches!(op, IntegerOp::Subtract)
                {
                    let x = self.instruction(format!("zext i8 {a} to i64"));
                    let y = self.instruction(format!("zext i8 {b} to i64"));
                    self.instruction(format!("sub i64 {x}, {y}"))
                } else if matches!(op, IntegerOp::Minimum | IntegerOp::Maximum) {
                    // Keep the left operand on ties and unordered comparisons.
                    // This preserves signed zero and the operand's NaN bits.
                    let choose = self.improves(result, *op, &a, &b)?;
                    let ty = self.repr(result)?;
                    let keep = self.instruction(format!("select {ty} {choose}, {b}, {a}"));
                    if aggregate(result) {
                        let drop = self.instruction(format!("select {ty} {choose}, {a}, {b}"));
                        self.drop_value(result, &drop);
                    }
                    keep
                } else if result.sequence_element().is_some() && matches!(op, IntegerOp::Add) {
                    self.concat(result, &a, &b, *position)?
                } else {
                    self.binary(*op, scalar(result)?, &a, &b, *position)?
                }
            }
            Value::Compare {
                op,
                left,
                right,
                rest,
            } => self.compare(*op, left, right, rest)?,
            Value::If {
                condition,
                then_value,
                else_value,
                result,
            } => {
                let yes = self.label();
                let no = self.label();
                let join = self.label();
                self.condition(condition, &yes, &no)?;
                self.block(&yes);
                let a = self.value(then_value)?;
                self.jump(&format!("{join}({a})"));
                self.block(&no);
                let b = self.value(else_value)?;
                self.jump(&format!("{join}({b})"));
                let out = self.fresh();
                self.block(&format!("{join}({out}: {})", self.repr(result)?));
                out
            }
        })
    }
}
