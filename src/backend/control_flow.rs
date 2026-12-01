//! Choose the C++ block layout without changing the LIR or its release sites.
use crate::ir::lir::{Function, Operation, Terminator};
use std::collections::BTreeSet;

pub(super) struct Layout {
    destination: Vec<usize>,
    next: Vec<Option<usize>>,
    labels: BTreeSet<usize>,
}

impl Layout {
    pub(super) fn new(
        function: &Function,
        compact: bool,
        releases_nothing: impl Fn(usize, usize, &Operation) -> bool,
    ) -> Self {
        let count = function.blocks.len();
        let forward = |index: usize| match &function.blocks[index].terminator {
            Terminator::Jump(target)
                if compact
                    && index != 0
                    && function.blocks[index].instructions.iter().enumerate().all(
                        |(position, op)| {
                            matches!(
                                op,
                                Operation::DescribeBinding { .. }
                                    | Operation::AnnotateBinding { .. }
                                    | Operation::AnnotateAccess { .. }
                                    | Operation::AnnotateEscape { .. }
                            ) || releases_nothing(index, position, op)
                        },
                    ) =>
            {
                Some(target.0)
            }
            _ => None,
        };
        let forward: Vec<_> = (0..count).map(forward).collect();
        let destination = destinations(&forward);
        let mut next = vec![None; count];
        let mut following = None;
        for index in (0..count)
            .rev()
            .filter(|&index| destination[index] == index)
        {
            if compact {
                next[index] = following;
            }
            following = Some(index);
        }
        let mut labels = BTreeSet::new();
        for (index, block) in function.blocks.iter().enumerate() {
            if destination[index] != index {
                continue;
            }
            let mut target = |index, to| {
                let to = destination[to];
                if next[index] != Some(to) {
                    labels.insert(to);
                }
            };
            match block.terminator {
                Terminator::Jump(to) => target(index, to.0),
                Terminator::Branch { yes, no, .. } => {
                    target(index, yes.0);
                    target(index, no.0);
                }
                _ => {}
            }
        }
        Self {
            destination,
            next,
            labels,
        }
    }

    pub(super) fn target(&self, block: usize) -> usize {
        self.destination[block]
    }

    pub(super) fn falls_through(&self, from: usize, to: usize) -> bool {
        self.next[from] == Some(to)
    }

    pub(super) fn has_label(&self, block: usize) -> bool {
        self.labels.contains(&block)
    }

    pub(super) fn has_labels(&self) -> bool {
        !self.labels.is_empty()
    }
}

fn destinations(forward: &[Option<usize>]) -> Vec<usize> {
    let mut destination: Vec<_> = forward
        .iter()
        .enumerate()
        .map(|(index, target)| target.is_none().then_some(index))
        .collect();
    let mut seen = vec![None; forward.len()];
    for start in 0..forward.len() {
        let mut block = start;
        let mut path = Vec::new();
        while destination[block].is_none() && seen[block] != Some(start) {
            seen[block] = Some(start);
            path.push(block);
            block = forward[block].unwrap();
        }
        // Preserve chains that encounter a cycle of empty jumps.
        let target = destination[block];
        for block in path {
            destination[block] = Some(target.unwrap_or(block));
        }
    }
    destination.into_iter().map(Option::unwrap).collect()
}

#[cfg(test)]
mod tests {
    use super::destinations;

    #[test]
    fn jump_chains_skip_empty_blocks_and_preserve_cycles() {
        let forward = [None, Some(2), Some(0), Some(4), Some(5), Some(4)];
        assert_eq!(destinations(&forward), [0, 0, 0, 3, 4, 5]);
    }
}
