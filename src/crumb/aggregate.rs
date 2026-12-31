//! Generate one pair of copy/drop functions per concrete aggregate type.
//! Reserving the id before visiting fields permits recursive Vec<Node> fields.
use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Layouts {
    ids: HashMap<Type, usize>,
    pending: Vec<Type>,
}

pub(super) fn aggregate(t: &Type) -> bool {
    matches!(
        t,
        Type::Record { .. } | Type::Tuple(_) | Type::Vector(_) | Type::Str | Type::Option(_)
    )
}

impl FunctionEmitter<'_> {
    pub(super) fn layout(&self, t: &Type) -> usize {
        let mut layouts = self.module.layouts.borrow_mut();
        let Layouts { ids, pending } = &mut *layouts;
        *ids.entry(t.clone()).or_insert_with(|| {
            pending.push(t.clone());
            pending.len() - 1
        })
    }

    pub(super) fn repr(&self, t: &Type) -> Result<String> {
        match t {
            Type::Record { .. } | Type::Tuple(_) => Ok(format!("$R{}", self.layout(t))),
            Type::Option(_) => Ok("ptr".into()),
            Type::Str | Type::Vector(_) => Ok("$Seq".into()),
            _ => scalar(t).map(str::to_owned),
        }
    }

    pub(super) fn element(&self, t: &Type) -> Result<String> {
        self.repr(&t.sequence_element().ok_or("expected a sequence")?)
    }

    pub(super) fn copy_value(&mut self, t: &Type, x: &str) -> String {
        if !aggregate(t) {
            return x.into();
        }
        let id = self.layout(t);
        self.instruction(format!("call @copy{id}({x})"))
    }

    pub(super) fn drop_value(&mut self, t: &Type, x: &str) {
        if aggregate(t) {
            let id = self.layout(t);
            self.emit(format!("call @drop{id}({x})"));
        }
    }

    pub(super) fn protect(&mut self, t: &Type, x: &str) {
        if aggregate(t) {
            let id = self.layout(t);
            self.snapshots.push(format!("call @drop{id}({x})"));
        }
    }

    pub(super) fn helpers(&mut self) -> Result<()> {
        let mut id = 0;
        let mut specializations = 0;
        loop {
            let t = self.module.layouts.borrow().pending.get(id).cloned();
            let Some(t) = t else { break };
            if !t.within_specialization_limit() {
                return unsupported("expanding aggregate types");
            }
            let ty = self.repr(&t)?;
            let fields = if let Type::Option(child) = &t {
                // Payload at offset zero keeps all borrowed pattern loads valid.
                let payload = self.repr(child)?;
                writeln!(self.module.text, "$Box{id} = type {{ {payload}, i64 }}").unwrap();
                vec![]
            } else if let Some(child) = t.sequence_element() {
                self.module.sequences = true;
                self.repr(&child)?;
                vec![]
            } else {
                let fields = self.program.record_layout(&t);
                // Check before enqueueing a growing field, while we still
                // have the declaration that introduced the specialization.
                if let Type::Record {
                    definition,
                    arguments,
                } = &t
                    && !arguments.is_empty()
                {
                    specializations += 1;
                    if specializations > crate::hir::MAX_SPECIALIZATIONS
                        || fields
                            .iter()
                            .any(|field| !field.within_specialization_limit())
                    {
                        return Err(definition
                            .position
                            .diagnostic(self.sources, "struct specialization limit exceeded"));
                    }
                }
                let mut names = fields
                    .iter()
                    .map(|f| self.repr(f))
                    .collect::<Result<Vec<_>>>()?;
                // Give empty records an addressable representation.
                if names.is_empty() {
                    names.push("i8".into());
                }
                writeln!(self.module.text, "{ty} = type {{ {} }}", names.join(", ")).unwrap();
                fields
            };
            for copy in [true, false] {
                let name = if copy { "copy" } else { "drop" };
                let ret = if copy {
                    format!(" -> {ty}")
                } else {
                    String::new()
                };
                writeln!(
                    self.module.text,
                    "fn @{name}{id}(%src: {ty}){ret} {{\n^entry:"
                )
                .unwrap();
                if let Type::Option(child) = &t {
                    self.option_helper(id, child, copy)?;
                    self.module.text.push_str("}\n\n");
                    continue;
                }
                let mut out = "%src".to_owned();
                if let Some(child) = t.sequence_element() {
                    let e = self.repr(&child)?;
                    if copy {
                        self.emit("%shared = call @retain(%src)");
                        self.emit("ret %shared");
                        writeln!(
                            self.module.text,
                            "}}\n\nfn @unique{id}(%src: $Seq) -> $Seq {{\n^entry:"
                        )
                        .unwrap();
                    }
                    // For a write, detach only a shared buffer. For a drop,
                    // destroy children only when this is the last owner.
                    self.emit("%detach = call @leave_shared(%src)");
                    if copy {
                        self.branch("%detach", "^visit", "^done");
                    } else {
                        self.branch("%detach", "^done", "^visit");
                    }
                    self.block("^done");
                    self.emit(if copy { "ret %src" } else { "ret" });
                    self.block("^visit");
                    if copy {
                        out = self.instruction(format!("call @copy_seq(%src, sizeof({e}))"));
                    }
                    // The shallow copy has its own allocation. Replace each
                    // borrowed child descriptor before returning the buffer.
                    if aggregate(&child) {
                        let base = self.part(&out, 0);
                        self.each(&out, &t, |this, i, x| {
                            if copy {
                                let y = this.copy_value(&child, x);
                                let ptr = this.at(&base, i, &e);
                                this.emit(format!("store {e} {y}, {ptr}"));
                            } else {
                                this.drop_value(&child, x);
                            }
                            Ok(())
                        })?;
                    }
                    if copy {
                        out = self.instruction(format!("call @tracked({out})"));
                    }
                    if !copy {
                        self.emit("call @free_seq(%src)");
                    }
                } else {
                    for (i, field) in fields.iter().enumerate() {
                        if !aggregate(field) {
                            continue;
                        }
                        let x = self.instruction(format!("extract {ty} %src, {i}"));
                        if copy {
                            let y = self.copy_value(field, &x);
                            out = self.instruction(format!("insert {ty} {out}, {i}, {y}"));
                        } else {
                            self.drop_value(field, &x);
                        }
                    }
                }
                if copy {
                    self.emit(format!("ret {out}"));
                } else {
                    self.emit("ret");
                }
                self.module.text.push_str("}\n\n");
            }
            id += 1;
        }
        Ok(())
    }

    pub(super) fn record(&mut self, t: &Type, fields: &[(usize, Value)]) -> Result<String> {
        let ty = self.repr(t)?;
        let mut result = String::from("zero");
        // Evaluate in source order, even for out-of-order named fields.
        for (i, v) in fields {
            let x = self.following(t, &result, v)?;
            result = self.instruction(format!("insert {ty} {result}, {i}, {x}"));
        }
        Ok(result)
    }

    pub(super) fn field(&mut self, v: &Value, index: usize, t: &Type) -> Result<String> {
        let owner = v.ty(self.locals);
        let ty = self.repr(&owner)?;
        let (s, owned) = if let Value::Local(id, pos) = v {
            self.init.read(*id, *pos);
            (self.load(*id)?, false)
        } else {
            (self.value(v)?, true)
        };
        let child = self.instruction(format!("extract {ty} {s}, {index}"));
        let x = self.copy_value(t, &child);
        if owned {
            self.drop_value(&owner, &s);
        }
        Ok(x)
    }
}
