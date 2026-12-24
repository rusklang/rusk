use super::{BasicBlock, BlockId, FunctionLowering, hir};
use crate::source::Position;
use std::collections::{HashMap, HashSet, VecDeque};

struct Binding {
    name: String,
    declaration: Position,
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
            let visit = |target: BlockId| {
                match &mut incoming[target.0] {
                    Some(prior) if missing.is_subset(prior) => return,
                    Some(prior) => prior.extend(&missing),
                    slot @ None => *slot = Some(missing.clone()),
                }
                work.push_back(target.0);
            };
            blocks[block].terminator.successors().for_each(visit);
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
    ) {
        self.initialization.bindings.insert(
            local.0,
            Binding {
                name: name.into(),
                declaration: position,
            },
        );
        self.initialization
            .record(self.active_block, local.0, Access::Declare);
    }

    pub(super) fn write_local(&mut self, local: hir::LocalId) {
        self.initialization
            .record(self.active_block, local.0, Access::Write);
    }

    pub(super) fn read_local(&mut self, local: hir::LocalId, position: Option<Position>) {
        self.initialization
            .record(self.active_block, local.0, Access::Read(position));
    }
}
