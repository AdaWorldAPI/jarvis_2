//! The deterministic J0/J1 replay fixture. One script, run in order, against
//! one resident [`World`] and one MOCK proposer worker:
//!
//! | step | case |
//! |---|---|
//! | `known` | a known observation: the one admitted method ON the changed field |
//! | `identical-repeat` | the same observation again |
//! | `known-agreeing-assertion` | known, with an external assertion that agrees |
//! | `novel-contradiction` | known, with an external assertion that disagrees |
//! | `unknown-class` | an observation of a class with no admitted behaviour |
//! | revisit before the change | the pending proposal is still current |
//! | dependency change | the world re-seals at a new source revision |
//! | revisit after the change | the pending proposal is invalidated, not reused |
//! | `stale-citation` | an observation citing the frame from before the change |
//! | `foreign-frame` | an observation citing another world's frame |
//! | worker terminated | the model worker is stopped |
//! | `known-while-worker-down` | known observation, no worker |
//! | `contradiction-while-worker-down` | needs a proposal, no worker |
//! | worker restarted | a fresh mock worker |
//! | `contradiction-after-restart` | the same contradiction, answered |

use lance_graph_contract::kanban::KanbanColumn;
use lance_graph_contract::revision::{CounterfactualVerdict, EvidentialEffect, RevisionVerdict};
use lance_graph_dt64::dr::{Frame, FrameRevisions, FrameStore};
use lance_graph_dt64::rubicon::EFFECT;

use crate::proposer::{MockScript, ProposerHandle, ProposerStats};
use crate::{step, Ledger, Observation, Revisit, Step, World, KNOWN_CLASS};

/// A class no store in this fixture registers.
pub const UNKNOWN_CLASS: u32 = 0x0001_0001;

/// The world's revisions before and after the dependency change.
pub const BEFORE: FrameRevisions = FrameRevisions {
    source: 1,
    relation_map: 1,
    coordinates: 1,
};
pub const AFTER: FrameRevisions = FrameRevisions {
    source: 2,
    relation_map: 1,
    coordinates: 1,
};

/// An observation of a Rubicon cycle in `Evaluation`.
#[must_use]
pub fn evaluation(
    seq: u32,
    class: u32,
    effect: EvidentialEffect,
    counterfactual: CounterfactualVerdict,
    asserted: Option<Option<KanbanColumn>>,
    cites: Frame,
) -> Observation {
    Observation {
        seq,
        class,
        changed: EFFECT,
        phase: KanbanColumn::Evaluation,
        verdict: RevisionVerdict {
            effect,
            counterfactual,
        },
        asserted,
        cites,
    }
}

/// One entry of the replay, in order.
#[derive(Debug, Clone)]
pub enum Event {
    Step(Step),
    Revisit {
        label: &'static str,
        found: Vec<Revisit>,
    },
    DependencyChanged {
        from: FrameRevisions,
        to: FrameRevisions,
    },
    WorkerTerminated,
    WorkerRestarted,
}

/// The whole replay and the final counters.
#[derive(Debug, Clone)]
pub struct Replay {
    pub events: Vec<Event>,
    pub ledger: Ledger,
    pub proposer: ProposerStats,
    /// The world's revisions at the end (the frame store is never reset by
    /// a worker restart).
    pub final_revisions: FrameRevisions,
    pub pending_at_end: usize,
    /// Live thoughts in the pool at the end (must equal `pending_at_end`).
    pub live_at_end: usize,
    /// One OGAR fieldview card per step whose class the world registers,
    /// rendered from the live world before it is dropped: `(seq, html)`.
    #[cfg(feature = "fieldview")]
    pub cards: Vec<(u32, String)>,
}

impl Replay {
    /// The step with `label`.
    ///
    /// # Panics
    /// If the script has no such step.
    #[must_use]
    pub fn step(&self, label: &str) -> &Step {
        self.events
            .iter()
            .find_map(|e| match e {
                Event::Step(s) if s.label == label => Some(s),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no step {label}"))
    }

    /// The revisit with `label`.
    ///
    /// # Panics
    /// If the script has no such revisit.
    #[must_use]
    pub fn revisit(&self, label: &str) -> &[Revisit] {
        self.events
            .iter()
            .find_map(|e| match e {
                Event::Revisit { label: l, found } if *l == label => Some(found.as_slice()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no revisit {label}"))
    }
}

/// Run the fixture once.
#[must_use]
pub fn run_replay() -> Replay {
    use CounterfactualVerdict::{Necessary, NotRun};
    use EvidentialEffect::IncreaseEligible;

    let mut world = World::new(BEFORE);
    let mut worker = ProposerHandle::spawn_mock(MockScript::Scripted);
    let mut events = Vec::new();
    let mut seq = 0u32;
    let mut next = || {
        seq += 1;
        seq
    };
    let go = |world: &mut World, worker: &mut ProposerHandle, label, obs: Observation| {
        Event::Step(step(world, worker, label, &obs))
    };

    let f0 = world.seal();
    let e = go(
        &mut world,
        &mut worker,
        "known",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            Necessary,
            None,
            f0.clone(),
        ),
    );
    events.push(e);
    let e = go(
        &mut world,
        &mut worker,
        "identical-repeat",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            Necessary,
            None,
            f0.clone(),
        ),
    );
    events.push(e);
    let e = go(
        &mut world,
        &mut worker,
        "known-agreeing-assertion",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            Necessary,
            Some(Some(KanbanColumn::Commit)),
            f0.clone(),
        ),
    );
    events.push(e);
    let e = go(
        &mut world,
        &mut worker,
        "novel-contradiction",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            NotRun,
            Some(Some(KanbanColumn::Commit)),
            f0.clone(),
        ),
    );
    events.push(e);
    let e = go(
        &mut world,
        &mut worker,
        "unknown-class",
        evaluation(
            next(),
            UNKNOWN_CLASS,
            IncreaseEligible,
            NotRun,
            None,
            f0.clone(),
        ),
    );
    events.push(e);

    events.push(Event::Revisit {
        label: "before-change",
        found: world.revisit_pending(),
    });
    world.advance(AFTER);
    events.push(Event::DependencyChanged {
        from: BEFORE,
        to: AFTER,
    });
    events.push(Event::Revisit {
        label: "after-change",
        found: world.revisit_pending(),
    });

    let e = go(
        &mut world,
        &mut worker,
        "stale-citation",
        evaluation(next(), KNOWN_CLASS, IncreaseEligible, Necessary, None, f0),
    );
    events.push(e);
    let foreign = FrameStore::new(AFTER).seal();
    let e = go(
        &mut world,
        &mut worker,
        "foreign-frame",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            Necessary,
            None,
            foreign,
        ),
    );
    events.push(e);

    worker.terminate();
    events.push(Event::WorkerTerminated);
    let f1 = world.seal();
    let e = go(
        &mut world,
        &mut worker,
        "known-while-worker-down",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            Necessary,
            None,
            f1.clone(),
        ),
    );
    events.push(e);
    let e = go(
        &mut world,
        &mut worker,
        "contradiction-while-worker-down",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            NotRun,
            Some(Some(KanbanColumn::Commit)),
            f1.clone(),
        ),
    );
    events.push(e);
    worker.restart();
    events.push(Event::WorkerRestarted);
    let e = go(
        &mut world,
        &mut worker,
        "contradiction-after-restart",
        evaluation(
            next(),
            KNOWN_CLASS,
            IncreaseEligible,
            NotRun,
            Some(Some(KanbanColumn::Commit)),
            f1,
        ),
    );
    events.push(e);

    world.discard_all();
    #[cfg(feature = "fieldview")]
    let cards = events
        .iter()
        .filter_map(|e| match e {
            Event::Step(s) => crate::fieldview::card(&world, s).map(|h| (s.seq, h)),
            _ => None,
        })
        .collect();
    let proposer = worker.stats();
    Replay {
        events,
        ledger: world.ledger,
        proposer,
        final_revisions: world.frames.revisions(),
        pending_at_end: world.pending.len(),
        live_at_end: world.overlay.live(),
        #[cfg(feature = "fieldview")]
        cards,
    }
}
