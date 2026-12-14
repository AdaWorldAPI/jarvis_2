//! Reported, not gated: cold preparation vs warm execution, latency
//! distribution, heap allocations and RSS for the J0/J1 paths.
//!
//! ```text
//! cargo +1.100.1 run --release --manifest-path jarvis-rs/crates/jarvis-cogwitness/Cargo.toml \
//!     --example economics
//! ```
//!
//! The proposer is the MOCK on a local thread: its numbers measure the
//! consumer seam plus a channel round trip, never a model.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use jarvis_cogwitness::fixture::{evaluation, run_replay, BEFORE};
use jarvis_cogwitness::proposer::{MockScript, ProposerHandle};
use jarvis_cogwitness::{Outcome, World, KNOWN_CLASS};
use lance_graph_contract::kanban::KanbanColumn;
use lance_graph_contract::revision::{CounterfactualVerdict, EvidentialEffect};

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        BYTES.fetch_add(l.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("VmRSS:"))
                .and_then(|v| v.split_whitespace().next()?.parse().ok())
        })
        .unwrap_or(0)
}

fn pct(v: &mut [u128], p: f64) -> u128 {
    v.sort_unstable();
    let i = ((v.len() - 1) as f64 * p).round() as usize;
    v[i]
}

fn measure(
    label: &str,
    n: usize,
    world: &mut World,
    worker: &mut ProposerHandle,
    asserted: Option<Option<KanbanColumn>>,
    cf: CounterfactualVerdict,
) {
    let mut ns = Vec::with_capacity(n);
    let (a0, b0) = (
        ALLOCS.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
    );
    let r0 = worker.stats().requests;
    for i in 0..n {
        let obs = evaluation(
            i as u32,
            KNOWN_CLASS,
            EvidentialEffect::IncreaseEligible,
            cf,
            asserted,
            world.seal(),
        );
        let t = Instant::now();
        let out = world.resolve(&obs, worker);
        ns.push(t.elapsed().as_nanos());
        std::hint::black_box(&out);
        if matches!(out, Outcome::Contradiction { .. }) {
            world.discard_all();
        }
    }
    let allocs = ALLOCS.load(Ordering::Relaxed) - a0;
    let bytes = BYTES.load(Ordering::Relaxed) - b0;
    let reqs = worker.stats().requests - r0;
    println!(
        "{label:<34} n={n:<6} p50={:>8} ns  p90={:>8} ns  p99={:>8} ns  max={:>9} ns  \
         allocs/op={:>6.1}  bytes/op={:>8.1}  model_requests={reqs}",
        pct(&mut ns, 0.50),
        pct(&mut ns, 0.90),
        pct(&mut ns, 0.99),
        pct(&mut ns, 1.0),
        allocs as f64 / n as f64,
        bytes as f64 / n as f64,
    );
}

fn main() {
    println!("REPORTED, NOT GATES. MOCK proposer (local thread), no model, no tokens.");
    println!("RSS at start: {} kB", rss_kb());

    let t = Instant::now();
    let a0 = ALLOCS.load(Ordering::Relaxed);
    let mut world = World::new(BEFORE);
    let cold_world = t.elapsed().as_nanos();
    let world_allocs = ALLOCS.load(Ordering::Relaxed) - a0;
    let t = Instant::now();
    let mut worker = ProposerHandle::spawn_mock(MockScript::Scripted);
    let cold_worker = t.elapsed().as_nanos();
    println!("cold: World::new (DT64 registration) = {cold_world} ns, {world_allocs} allocs");
    println!("cold: mock worker thread spawn       = {cold_worker} ns");

    // Warm paths.
    measure(
        "known (native, no assertion)",
        10_000,
        &mut world,
        &mut worker,
        None,
        CounterfactualVerdict::Necessary,
    );
    measure(
        "known + agreeing assertion",
        10_000,
        &mut world,
        &mut worker,
        Some(Some(KanbanColumn::Commit)),
        CounterfactualVerdict::Necessary,
    );
    measure(
        "contradiction (1 mock turn)",
        2_000,
        &mut world,
        &mut worker,
        Some(Some(KanbanColumn::Commit)),
        CounterfactualVerdict::NotRun,
    );

    // A stale citation: refused before anything runs.
    let stale = world.seal();
    world.advance(jarvis_cogwitness::fixture::AFTER);
    let mut ns = Vec::new();
    for i in 0..10_000u32 {
        let obs = evaluation(
            i,
            KNOWN_CLASS,
            EvidentialEffect::IncreaseEligible,
            CounterfactualVerdict::Necessary,
            None,
            stale.clone(),
        );
        let t = Instant::now();
        std::hint::black_box(world.resolve(&obs, &mut worker));
        ns.push(t.elapsed().as_nanos());
    }
    println!(
        "{:<34} n=10000  p50={:>8} ns  p99={:>8} ns",
        "stale citation (refused)",
        pct(&mut ns, 0.5),
        pct(&mut ns, 0.99)
    );

    let t = Instant::now();
    let r = run_replay();
    println!(
        "full replay fixture (cold world + worker, 10 observations): {} ns; model requests {}, native runs {}",
        t.elapsed().as_nanos(),
        r.proposer.requests,
        r.ledger.native_runs
    );
    println!("RSS at end: {} kB", rss_kb());
}
