//! J1-R: falsifiers for the review of the J0/J1 witness (EXO-617).
//! The proposer is still the deterministic MOCK, apart from the local fakes
//! defined here.

use std::time::{Duration, Instant};

use jarvis_cogwitness::fixture::{evaluation, run_replay, BEFORE};
use jarvis_cogwitness::proposer::{
    Answer, Ask, MockScript, Proposer, ProposerHandle, ProposerStats, Unavailable,
};
use jarvis_cogwitness::{Outcome, Proposal, Revisit, World, KNOWN_CLASS};
use lance_graph_contract::kanban::KanbanColumn;
use lance_graph_contract::revision::{CounterfactualVerdict, EvidentialEffect};

/// LIVE lanes in the thought-git pool (W1..=63).
const LIVE: usize = 63;

fn contradiction(world: &World, seq: u32) -> jarvis_cogwitness::Observation {
    evaluation(
        seq,
        KNOWN_CLASS,
        EvidentialEffect::IncreaseEligible,
        CounterfactualVerdict::NotRun,
        Some(Some(KanbanColumn::Commit)),
        world.seal(),
    )
}

/// Under slot pressure, every pending handle refers to a live thought and
/// every live thought has a pending handle: residency stays bounded at 63,
/// displaced handles are dropped (FIFO), and a displaced handle is refused.
/// Falsified by keeping handles after displacement (pending > live) or by
/// leaking a thought without a handle (live > pending).
#[test]
fn consecutive_unresolved_proposals_stay_bounded_under_slot_pressure() {
    for n in [64u32, 128] {
        let mut world = World::new(BEFORE);
        let mut p = ProposerHandle::spawn_mock(MockScript::Scripted);
        let mut first = None;
        for seq in 0..n {
            let out = world.resolve(&contradiction(&world, seq), &mut p);
            let Outcome::Contradiction {
                proposal: Proposal::Judged { .. },
                ..
            } = out
            else {
                panic!("n={n} seq={seq}: {out:?}");
            };
            if seq == 0 {
                first = Some(world.pending[0].thought.clone());
            }
            assert_eq!(
                world.overlay.live(),
                world.pending.len(),
                "n={n} seq={seq}: handles and live thoughts agree"
            );
            assert!(world.pending.len() <= LIVE);
        }
        let n_us = usize::try_from(n).unwrap();
        assert_eq!(world.pending.len(), LIVE, "n={n}");
        assert_eq!(world.ledger.thoughts_placed, n);
        assert_eq!(
            usize::try_from(world.ledger.thoughts_displaced).unwrap(),
            n_us - LIVE,
            "n={n}: anti-vacuity, pressure fired"
        );
        // FIFO: exactly the newest 63 remain.
        let seqs: Vec<u32> = world.pending.iter().map(|p| p.seq).collect();
        assert_eq!(seqs, ((n - 63)..n).collect::<Vec<_>>(), "n={n}");
        // The first thought's handle is refused, although its lane is reused.
        let first = first.unwrap();
        assert!(world.overlay.replay(&first, |_| ()).is_err(), "n={n}");
        // Every remaining handle is current; none is reported stale.
        let found = world.revisit_pending();
        assert_eq!(found.len(), LIVE);
        assert!(found.iter().all(|r| matches!(r, Revisit::Current { .. })));
        assert_eq!(p.stats().requests, n, "one turn per unresolved observation");
        world.discard_all();
        assert_eq!(world.overlay.live(), 0);
        assert_eq!(world.ledger.durable_writes, 0);
    }
}

/// The replay fixture ends with no live thought and no handle.
#[test]
fn the_fixture_leaves_nothing_resident() {
    let r = run_replay();
    assert_eq!((r.pending_at_end, r.live_at_end), (0, 0));
    assert_eq!(r.ledger.thoughts_placed, r.ledger.thoughts_discarded);
    assert_eq!(r.ledger.thoughts_displaced, 0);
}

/// A turn is bounded in time as well as in count: a worker that answers
/// late is `TimedOut`, the native decision stands, nothing is placed, and
/// known observations keep resolving without the worker.
#[test]
fn a_late_answer_times_out_and_the_world_keeps_going() {
    let mut world = World::new(BEFORE);
    let mut p =
        ProposerHandle::spawn_mock(MockScript::Stall(400)).with_timeout(Duration::from_millis(40));
    let t = Instant::now();
    let out = world.resolve(&contradiction(&world, 1), &mut p);
    let waited = t.elapsed();
    assert_eq!(
        out,
        Outcome::Contradiction {
            native: Some(KanbanColumn::Plan),
            asserted: Some(KanbanColumn::Commit),
            proposal: Proposal::WorkerUnavailable,
        }
    );
    assert!(
        waited < Duration::from_millis(400),
        "bounded by the timeout, not the worker"
    );
    assert_eq!(p.stats().timed_out, 1);
    assert_eq!(world.ledger.thoughts_placed, 0);
    assert!(world.pending.is_empty());
    let known = evaluation(
        2,
        KNOWN_CLASS,
        EvidentialEffect::IncreaseEligible,
        CounterfactualVerdict::Necessary,
        None,
        world.seal(),
    );
    assert_eq!(
        world.resolve(&known, &mut p),
        Outcome::Native {
            next: Some(KanbanColumn::Commit)
        }
    );
    assert_eq!(p.stats().requests, 1);
}

/// A proposer is anything implementing the two-method trait; the resolver
/// never sees the mock's thread. This local fake answers with a candidate
/// for another phase than the one asked about, which must be refused as a
/// mismatch without placing a thought.
struct Restating {
    stats: ProposerStats,
}

impl Proposer for Restating {
    fn ask(&mut self, ask: Ask) -> Result<Answer, Unavailable> {
        self.stats.requests += 1;
        let Ask::Candidate { question } = ask else {
            return Err(Unavailable::Terminated);
        };
        let line = question
            .lines()
            .find(|l| l.trim_start().starts_with("CANDIDATE "))
            .unwrap()
            .replace("phase=Evaluation", "phase=Planning")
            .replace("<ANSWER>", "Commit");
        self.stats.answered += 1;
        Ok(Answer::Text(line))
    }
    fn stats(&self) -> ProposerStats {
        self.stats
    }
}

#[test]
fn any_proposer_is_judged_the_same_way() {
    let mut world = World::new(BEFORE);
    let mut fake = Restating {
        stats: ProposerStats::default(),
    };
    let out = world.resolve(&contradiction(&world, 1), &mut fake);
    assert_eq!(
        out,
        Outcome::Contradiction {
            native: Some(KanbanColumn::Plan),
            asserted: Some(KanbanColumn::Commit),
            proposal: Proposal::Mismatch,
        }
    );
    assert_eq!(fake.stats.requests, 1);
    assert_eq!(world.overlay.live(), 0);
}

/// Outstanding work is bounded, not only the caller's wait: a timed-out turn
/// still occupies the worker, and the next turn is refused (`Saturated`)
/// instead of queueing behind it. Once the stalled turn finishes, turns are
/// accepted again. Known observations never need the worker.
#[test]
fn work_left_by_a_timeout_saturates_the_worker_instead_of_queueing() {
    let mut world = World::new(BEFORE);
    let mut p =
        ProposerHandle::spawn_mock(MockScript::Stall(300)).with_timeout(Duration::from_millis(30));
    let first = world.resolve(&contradiction(&world, 1), &mut p);
    assert!(matches!(
        first,
        Outcome::Contradiction {
            proposal: Proposal::WorkerUnavailable,
            ..
        }
    ));
    assert_eq!(p.stats().timed_out, 1);
    assert_eq!(
        p.outstanding(),
        1,
        "the timed-out turn still occupies the worker"
    );

    let t = Instant::now();
    let second = world.resolve(&contradiction(&world, 2), &mut p);
    assert!(matches!(
        second,
        Outcome::Contradiction {
            proposal: Proposal::WorkerUnavailable,
            ..
        }
    ));
    assert!(
        t.elapsed() < Duration::from_millis(30),
        "refused at once, not waited"
    );
    assert_eq!(p.stats().saturated, 1);

    let known = evaluation(
        3,
        KNOWN_CLASS,
        EvidentialEffect::IncreaseEligible,
        CounterfactualVerdict::Necessary,
        None,
        world.seal(),
    );
    assert!(matches!(
        world.resolve(&known, &mut p),
        Outcome::Native { .. }
    ));

    // The stalled turn finishes; the worker accepts turns again.
    let deadline = Instant::now() + Duration::from_secs(5);
    while p.outstanding() > 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(p.outstanding(), 0);
    let _ = world.resolve(&contradiction(&world, 4), &mut p);
    assert_eq!(
        p.stats().saturated,
        1,
        "not refused once the worker is free"
    );
    assert_eq!(
        p.stats().requests,
        3,
        "the known observation made no request"
    );
}
