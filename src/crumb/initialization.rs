//! Check definite assignment on the same edges as the emitted program.
//! Cleanup loads are internal ownership operations, not source reads.
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Default)]
struct Block {
    accesses: Vec<(usize, Access)>,
    edges: Vec<String>,
}

enum Access {
    Declare,
    Write,
    Read(Option<Position>),
}

#[derive(Default)]
pub(super) struct Initialization {
    bindings: HashMap<usize, (String, Position)>,
    blocks: HashMap<String, Block>,
    current: String,
}

impl Initialization {
    pub(super) fn start(&mut self, label: &str) {
        self.current = label.split('(').next().unwrap().into();
    }

    pub(super) fn edge(&mut self, target: &str) {
        let label = target.split('(').next().unwrap();
        self.blocks
            .entry(self.current.clone())
            .or_default()
            .edges
            .push(label.into());
    }

    fn record(&mut self, id: LocalId, access: Access) {
        if self.bindings.contains_key(&id.0) {
            self.blocks
                .entry(self.current.clone())
                .or_default()
                .accesses
                .push((id.0, access));
        }
    }

    pub(super) fn declare(&mut self, id: LocalId, name: &str, pos: Position) {
        self.bindings.insert(id.0, (name.into(), pos));
        self.record(id, Access::Declare);
    }

    pub(super) fn read(&mut self, id: LocalId, pos: Option<Position>) {
        self.record(id, Access::Read(pos));
    }

    pub(super) fn write(&mut self, id: LocalId) {
        self.record(id, Access::Write);
    }

    pub(super) fn validate(&self, sources: &SourceFiles) -> Result<()> {
        if self.bindings.is_empty() {
            return Ok(());
        }
        // Entry has no missing bindings. At joins, one uninitialized path
        // suffices. Revisit backedges only when they add a new such path.
        let mut incoming = HashMap::from([("", HashSet::new())]);
        let mut queue = VecDeque::from([""]);
        while let Some(label) = queue.pop_front() {
            let Some(block) = self.blocks.get(label) else {
                continue;
            };
            let mut missing = incoming[label].clone();
            for (id, access) in &block.accesses {
                match access {
                    Access::Declare => {
                        missing.insert(*id);
                    }
                    Access::Write => {
                        missing.remove(id);
                    }
                    Access::Read(pos) if missing.contains(id) => {
                        let (name, declaration) = &self.bindings[id];
                        return Err(pos.unwrap_or(*declaration).diagnostic(
                            sources,
                            format!("variable used before initialization: '{name}'"),
                        ));
                    }
                    Access::Read(_) => {}
                }
            }
            for edge in &block.edges {
                let target = edge.as_str();
                if incoming
                    .get(target)
                    .is_some_and(|old| missing.is_subset(old))
                {
                    continue;
                }
                incoming.entry(target).or_default().extend(&missing);
                queue.push_back(target);
            }
        }
        Ok(())
    }
}
