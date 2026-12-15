use super::{
    BasicBlock, BlockId, CallArgument, FunctionId, FunctionLowering, LocalId, Operand, Operation,
    Terminator, Type, hir,
};
use crate::source::Position;
use std::collections::{HashMap, HashSet, VecDeque};

struct Binding {
    name: String,
    declaration: Position,
    flag: Option<LocalId>,
}

enum Access {
    Declare,
    Write,
    Read(Option<Position>),
}

#[derive(Default)]
pub(super) struct Initialization {
    bindings: HashMap<usize, Binding>,
    accesses: HashMap<usize, Vec<(usize, Access)>>,
}

impl Initialization {
    fn record(&mut self, block: BlockId, local: usize, access: Access) {
        if self.bindings.contains_key(&local) {
            self.accesses
                .entry(block.0)
                .or_default()
                .push((local, access));
        }
    }

    // Union at a join retains any path on which a declaration still lacks a value.
    pub(super) fn validate(&self, blocks: &[BasicBlock]) -> Result<(), (Position, String)> {
        if self.bindings.is_empty() {
            return Ok(());
        }
        let mut incoming = vec![None; blocks.len()];
        incoming[0] = Some(HashSet::new());
        let mut work = VecDeque::from([0]);
        while let Some(block) = work.pop_front() {
            let mut missing = incoming[block].clone().unwrap();
            for (local, access) in self.accesses.get(&block).into_iter().flatten() {
                match access {
                    Access::Declare => {
                        missing.insert(*local);
                    }
                    Access::Write => {
                        missing.remove(local);
                    }
                    Access::Read(position) if missing.contains(local) => {
                        let binding = &self.bindings[local];
                        return Err((
                            position.unwrap_or(binding.declaration),
                            format!("variable used before initialization: '{}'", binding.name),
                        ));
                    }
                    Access::Read(_) => {}
                }
            }
            let mut visit = |target: BlockId| {
                match &mut incoming[target.0] {
                    Some(prior) if missing.is_subset(prior) => return,
                    Some(prior) => prior.extend(&missing),
                    slot @ None => *slot = Some(missing.clone()),
                }
                work.push_back(target.0);
            };
            match blocks[block].terminator {
                Terminator::Branch {
                    if_true, if_false, ..
                } => {
                    visit(if_true);
                    visit(if_false);
                }
                Terminator::Jump(target) => visit(target),
                _ => {}
            }
        }
        Ok(())
    }
}

impl FunctionLowering<'_> {
    pub(super) fn declare_uninitialized(
        &mut self,
        local: hir::LocalId,
        name: &str,
        position: Position,
        can_have_hook: bool,
    ) {
        let flag = can_have_hook.then(|| {
            let flag = self.local(Type::Bool);
            self.operations.push(Operation::Assign {
                destination: flag,
                value: Operand::Bool(false),
            });
            flag
        });
        self.initialization.bindings.insert(
            local.0,
            Binding {
                name: name.into(),
                declaration: position,
                flag,
            },
        );
        self.initialization
            .record(self.active_block, local.0, Access::Declare);
    }

    pub(super) fn write_local(&mut self, local: hir::LocalId) {
        if let Some(flag) = self
            .initialization
            .bindings
            .get(&local.0)
            .and_then(|binding| binding.flag)
        {
            self.operations.push(Operation::Assign {
                destination: flag,
                value: Operand::Bool(true),
            });
        }
        self.initialization
            .record(self.active_block, local.0, Access::Write);
    }

    pub(super) fn read_local(&mut self, local: hir::LocalId, position: Option<Position>) {
        self.initialization
            .record(self.active_block, local.0, Access::Read(position));
    }

    pub(super) fn assign_with_hook(&mut self, destination: hir::LocalId, call: &hir::Call) {
        let Some(binding) = self.initialization.bindings.get(&destination.0) else {
            self.call(call, None);
            return;
        };
        let flag = binding
            .flag
            .expect("assignment hook has an initialization flag");
        let dst = LocalId(destination.0);
        let rhs = self.call_argument(call, 1, &call.arguments[1]);
        let update = self.new_block();
        let first = self.new_block();
        let done = self.new_block();
        self.branch(Operand::Local(flag), update, first);
        self.start_block(update);
        self.operations.push(Operation::Call {
            destination: None,
            function: FunctionId(call.function.0),
            position: Some(call.position),
            arguments: vec![CallArgument::Ref(dst), rhs],
        });
        self.end_block(Terminator::Jump(done));
        self.start_block(first);
        let value = match rhs {
            CallArgument::Value(value) => value,
            CallArgument::Ref(local) => Operand::Local(local),
            CallArgument::FieldRef { root, index, ty } => {
                self.field_load(Operand::Local(root).into(), index, ty)
            }
        };
        self.operations.push(Operation::Assign {
            destination: dst,
            value,
        });
        self.end_block(Terminator::Jump(done));
        self.start_block(done);
        self.write_local(destination);
    }
}
