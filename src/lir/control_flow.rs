//! Control-flow edges, jump threading and unreachable block elimination.
use super::{BasicBlock, BlockId, Function, Program, Terminator};

impl Program {
    pub(crate) fn simplify_control_flow(&mut self) {
        for function in std::iter::once(&mut self.entry).chain(&mut self.functions) {
            simplify(function);
        }
    }
}

impl Terminator {
    // Retain both edges of a branch, even when they share a destination.
    // Initialization diagnostics rely on visiting the true edge first.
    pub(super) fn successors(&self) -> impl Iterator<Item = BlockId> {
        let edges = match *self {
            Self::Jump(to) => [Some(to), None],
            Self::Branch {
                if_true, if_false, ..
            } => [Some(if_true), Some(if_false)],
            Self::Return(_) | Self::Fail(_) | Self::Unreachable => [None, None],
        };
        edges.into_iter().flatten()
    }
}

impl Function {
    pub(super) fn predecessors(&self) -> Vec<Vec<usize>> {
        let mut incoming = vec![Vec::new(); self.blocks.len()];
        for (from, block) in self.blocks.iter().enumerate() {
            for to in block.terminator.successors() {
                incoming[to.0].push(from);
            }
        }
        incoming
    }
}

fn visit_targets(terminator: &mut Terminator, mut visit: impl FnMut(&mut BlockId)) {
    match terminator {
        Terminator::Jump(to) => visit(to),
        Terminator::Branch {
            if_true, if_false, ..
        } => {
            visit(if_true);
            visit(if_false);
        }
        Terminator::Return(_) | Terminator::Fail(_) | Terminator::Unreachable => {}
    }
}

fn destinations(blocks: &[BasicBlock]) -> Vec<usize> {
    // Entry stays in slot zero. Keep cycles intact, including infinite loops
    // containing no operations. Resolve shared tails only once.
    let mut target: Vec<_> = (0..blocks.len()).collect();
    let mut done = vec![false; blocks.len()];
    done[0] = true;
    let mut path = Vec::new();
    for start in 1..blocks.len() {
        let mut index = start;
        while !done[index] {
            done[index] = true;
            let block = &blocks[index];
            if block.operations.is_empty()
                && let Terminator::Jump(next) = block.terminator
            {
                path.push(index);
                index = next.0;
            } else {
                break;
            }
        }
        let end = target[index];
        if !path.contains(&end) {
            for &source in &path {
                target[source] = end;
            }
        }
        path.clear();
    }
    target
}

fn simplify(function: &mut Function) {
    let blocks = &mut function.blocks;
    if blocks.len() == 1 {
        return;
    }
    let target = destinations(blocks);
    for block in blocks.iter_mut() {
        let terminator = &mut block.terminator;
        visit_targets(terminator, |to| to.0 = target[to.0]);
        if let Terminator::Branch {
            if_true, if_false, ..
        } = terminator
            && if_true.0 == if_false.0
        {
            *terminator = Terminator::Jump(*if_true);
        }
    }
    let live = reachable(blocks);
    retain_blocks(blocks, &live);
}

fn reachable(blocks: &[BasicBlock]) -> Vec<bool> {
    let mut live = vec![false; blocks.len()];
    live[0] = true;
    let mut pending = vec![0];
    while let Some(index) = pending.pop() {
        for to in blocks[index].terminator.successors() {
            if !live[to.0] {
                live[to.0] = true;
                pending.push(to.0);
            }
        }
    }
    live
}

fn retain_blocks(blocks: &mut Vec<BasicBlock>, live: &[bool]) {
    if live.iter().all(|&used| used) {
        return;
    }
    let mut remap = vec![0; blocks.len()];
    let mut next = 0;
    let mut old = 0;
    blocks.retain(|_| {
        let keep = live[old];
        remap[old] = next;
        next += usize::from(keep);
        old += 1;
        keep
    });
    for block in blocks {
        visit_targets(&mut block.terminator, |to| to.0 = remap[to.0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lir::{Operand, Operation};

    fn block(terminator: Terminator) -> BasicBlock {
        BasicBlock {
            operations: vec![],
            terminator,
        }
    }
    fn jump(index: usize) -> BasicBlock {
        block(Terminator::Jump(BlockId(index)))
    }

    #[test]
    fn parallel_edges_and_disconnected_cycles() {
        let f = Function {
            track_caller: false,
            locals: vec![],
            ref_parameters: vec![],
            borrowed_parameters: vec![],
            return_type: None,
            blocks: vec![
                block(Terminator::Branch {
                    condition: Operand::Bool(true),
                    if_true: BlockId(1),
                    if_false: BlockId(1),
                }),
                jump(0),
                jump(2),
            ],
        };
        assert_eq!(f.predecessors(), [vec![1], vec![0, 0], vec![2]]);
        assert_eq!(reachable(&f.blocks), [true, true, false]);
    }

    #[test]
    fn threads_chains_without_crossing_effects_or_cycles() {
        let mut blocks = vec![
            block(Terminator::Return(None)),
            jump(2),
            jump(0),
            jump(4),
            jump(5),
            jump(4),
            jump(1),
            jump(0),
            jump(7),
        ];
        blocks[7].operations.push(Operation::FlushOutput);
        assert_eq!(destinations(&blocks), [0, 0, 0, 3, 4, 5, 0, 7, 7]);
    }

    #[test]
    fn preserves_entry_and_back_edges_when_renumbering() {
        let branch = |yes, no| {
            block(Terminator::Branch {
                condition: Operand::Bool(true),
                if_true: BlockId(yes),
                if_false: BlockId(no),
            })
        };
        let mut f = Function {
            track_caller: false,
            locals: vec![],
            ref_parameters: vec![],
            borrowed_parameters: vec![],
            return_type: None,
            blocks: vec![
                branch(1, 2),
                jump(4),
                jump(1),
                block(Terminator::Unreachable),
                branch(5, 6),
                jump(0),
                block(Terminator::Return(None)),
            ],
        };
        simplify(&mut f);
        assert_eq!(f.blocks.len(), 3);
        assert!(matches!(
            f.blocks[0].terminator,
            Terminator::Jump(BlockId(1))
        ));
        assert!(matches!(
            f.blocks[1].terminator,
            Terminator::Branch {
                if_true: BlockId(0),
                if_false: BlockId(2),
                ..
            }
        ));
        f.validate_control_flow("renumbered");
    }
}
