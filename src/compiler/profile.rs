//! Test-only exclusive timings and heap traffic. The HIR pass is single-threaded.
//! Keep the allocation hook free of formatting, locks and heap allocation.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    time::Instant,
};

#[derive(Clone, Copy)]
pub(crate) enum Phase {
    Other,
    Contracts,
    Signatures,
    Prove,
    Infer,
    Instantiate,
    Bodies,
    Definition,
    Specialize,
    Intern,
    Lookup,
    Scope,
}

const N: usize = Phase::Scope as usize + 1;

#[derive(Clone, Copy)]
pub(crate) enum Metric {
    InstanceHit,
    ProofHit,
    TypeHit,
    TypeMiss,
    TemplateHit,
    BindingsCopied,
}
const METRICS: usize = Metric::BindingsCopied as usize + 1;

pub(crate) fn count_event(metric: Metric, n: usize) {
    EVENTS.with(|events| events[metric as usize].update(|v| v + n));
}
#[derive(Clone, Copy, Default, serde::Serialize)]
struct Sample {
    calls: usize,
    ns: u64,
    allocations: usize,
    requested_bytes: usize,
}

thread_local! {
    static EVENTS: [Cell<usize>; METRICS] = const { [const { Cell::new(0) }; METRICS] };
    pub(super) static LIBRARY_NS: Cell<u64> = const { Cell::new(0) };
    static ACTIVE: Cell<Option<Phase>> = const { Cell::new(None) };
    static CLOCK: Cell<Option<Instant>> = const { Cell::new(None) };
    static STATS: [Cell<Sample>; N] = const {
        [const { Cell::new(Sample {calls:0, ns:0, allocations:0, requested_bytes:0}) }; N]
    };
}

struct Counter;
#[global_allocator]
static ALLOCATOR: Counter = Counter;

fn count(bytes: usize) {
    let _ = ACTIVE.try_with(|active| {
        if let Some(phase) = active.get() {
            let _ = STATS.try_with(|stats| {
                let slot = &stats[phase as usize];
                let mut sample = slot.get();
                sample.allocations = sample.allocations.wrapping_add(1);
                sample.requested_bytes = sample.requested_bytes.wrapping_add(bytes);
                slot.set(sample);
            });
        }
    });
}

// SAFETY: all four operations delegate to the same system allocator with
// the original pointers, sizes and alignments. Bookkeeping never touches them.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn switch(next: Option<Phase>) -> Option<Phase> {
    let now = Instant::now();
    let prev = ACTIVE.with(|p| p.replace(next));
    let start = CLOCK.with(|t| t.replace(Some(now)));
    if let (Some(p), Some(start)) = (prev, start) {
        STATS.with(|s| {
            s[p as usize].update(|mut row| {
                row.ns += now.duration_since(start).as_nanos() as u64;
                row
            })
        });
    }
    prev
}

pub(crate) struct Guard(Option<Phase>);
impl Drop for Guard {
    fn drop(&mut self) {
        switch(self.0);
    }
}

pub(crate) fn enter(phase: Phase) -> Guard {
    let guard = Guard(switch(Some(phase)));
    STATS.with(|s| {
        s[phase as usize].update(|mut row| {
            row.calls += 1;
            row
        })
    });
    guard
}

#[test]
#[ignore = "run via tests/benchmark_traits.py"]
fn measure() {
    use std::path::Path;
    let path = std::env::var("RUSK_PROFILE_INPUT").unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    // Include worker time in the wall clock. The allocation hook only
    // measures the single-threaded semantic pass below.
    let start = Instant::now();
    let unit = crate::compiler::load(&text, Path::new(&path)).unwrap();
    let load_ns = start.elapsed().as_nanos();
    EVENTS.with(|e| e.iter().for_each(|slot| slot.set(0)));
    STATS.with(|s| s.iter().for_each(|slot| slot.set(Sample::default())));
    let guard = enter(Phase::Other);
    let program = unit.checked_hir().unwrap();
    drop(guard);
    let [
        other,
        contracts,
        signatures,
        prove,
        infer,
        instantiate,
        bodies,
        definition,
        specialize,
        intern,
        lookup,
        scope,
    ] = STATS.with(|s| s.each_ref().map(Cell::get));
    let [
        instances,
        proofs,
        shared_types,
        new_types,
        templates,
        copied,
    ] = EVENTS.with(|events| events.each_ref().map(Cell::get));
    let report = serde_json::json!({
        "load_ns": load_ns, "library_ns": LIBRARY_NS.get(),
        "instance_hits":instances,"proof_hits":proofs, "type_hits": shared_types,
        "new_types": new_types, "template_hits":templates, "bindings_copied":copied,
        "definition":definition, "specialize":specialize, "intern":intern,
        "lookup":lookup, "scope":scope,
        "functions": program.functions.len(), "other":other, "contracts":contracts,
        "signatures":signatures, "prove":prove, "infer":infer, "instantiate":instantiate, "bodies":bodies,
    });
    println!("RUSK_PROFILE {report}");
}
