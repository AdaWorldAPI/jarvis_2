//! J0/J1 witness tests. Each test names the claim it can falsify. The
//! proposer is the deterministic MOCK; nothing here says anything about a
//! real model.
//!
//! Disable controls (each must turn at least one test here red):
//! `--features disable-native-resolution`, `disable-frame-check`,
//! `disable-claim-judgement`.

use jarvis_cogwitness::fixture::{evaluation, run_replay, AFTER, BEFORE, UNKNOWN_CLASS};
use jarvis_cogwitness::proposer::{MockScript, ProposerHandle};
use jarvis_cogwitness::{Outcome, PlanRefusal, Proposal, Revisit, Unbound, World, KNOWN_CLASS};
use lance_graph_contract::kanban::KanbanColumn;
use lance_graph_contract::revision::{CounterfactualVerdict, EvidentialEffect, RevisionVerdict};
use lance_graph_dt64::dr::{FrameRefusal, FrameStore};
use lance_graph_dt64::rubicon::{register_rubicon, RubiconView, ROUTE_ON_REVISION};
use lance_graph_dt64::{BindStore, Refusal};
use lance_graph_flow::{run, FlowRefusal};

const EFFECTS: [EvidentialEffect; 3] = [
    EvidentialEffect::IncreaseEligible,
    EvidentialEffect::NoIncrease,
    EvidentialEffect::Suspend,
];
const COUNTERFACTUALS: [CounterfactualVerdict; 3] = [
    CounterfactualVerdict::Necessary,
    CounterfactualVerdict::Dispensable,
    CounterfactualVerdict::NotRun,
];

/// Independent oracle: the route table from `Evaluation`, written out from
/// the contract's documentation, not computed by it.
fn oracle(effect: EvidentialEffect, cf: CounterfactualVerdict) -> Option<KanbanColumn> {
    match (effect, cf) {
        (EvidentialEffect::IncreaseEligible, CounterfactualVerdict::Necessary) => {
            Some(KanbanColumn::Commit)
        }
        (EvidentialEffect::IncreaseEligible | EvidentialEffect::NoIncrease, _) => {
            Some(KanbanColumn::Plan)
        }
        (EvidentialEffect::Suspend, _) => None,
    }
}

fn world() -> (World, ProposerHandle) {
    (
        World::new(BEFORE),
        ProposerHandle::spawn_mock(MockScript::Scripted),
    )
}

/// Claim 1: a known observation is resolved by the admitted native method
/// with zero generative calls, and agrees with the independent oracle on all
/// nine verdicts. Falsified by a hidden model call on the known path
/// (`disable-native-resolution` turns it red).
#[test]
fn known_observations_resolve_natively_with_no_model_call() {
    let (mut w, mut p) = world();
    let mut seen = [0usize; 3];
    for (i, effect) in EFFECTS.into_iter().enumerate() {
        for (j, cf) in COUNTERFACTUALS.into_iter().enumerate() {
            let seq = u32::try_from(i * 3 + j).unwrap();
            let obs = evaluation(seq, KNOWN_CLASS, effect, cf, None, w.seal());
            let out = w.resolve(&obs, &mut p);
            assert_eq!(
                out,
                Outcome::Native {
                    next: oracle(effect, cf)
                },
                "{effect:?}/{cf:?}"
            );
            seen[match oracle(effect, cf) {
                Some(KanbanColumn::Commit) => 0,
                Some(_) => 1,
                None => 2,
            }] += 1;
        }
    }
    assert_eq!(
        seen,
        [1, 5, 3],
        "anti-vacuity: Commit, Plan and Hold all reached"
    );
    assert_eq!(p.stats().requests, 0, "no model request on any known path");
    assert_eq!(w.ledger.native_runs, 9);
    assert_eq!(w.ledger.thoughts_placed, 0);
}

/// Claim 2 (as far as the seam allows): an identical observation needs no
/// model, but IS recomputed. The owner seam retains no results
/// (`Overlay::replay` is a full recompute by design); this test pins that,
/// so a hidden cache would turn it red. GAP-RETAIN.
#[test]
fn an_identical_observation_is_recomputed_natively_never_from_a_consumer_cache() {
    let r = run_replay();
    let a = r.step("known");
    let b = r.step("identical-repeat");
    assert_eq!(a.outcome, b.outcome);
    assert_eq!((a.model_requests, b.model_requests), (0, 0));
    assert_eq!(
        (a.native_runs, b.native_runs),
        (1, 1),
        "recomputed, not reused"
    );
}

/// Claim 3: after a dependency changes, a retained reference (a pending
/// proposal's thought and frame, an observation's citation) is refused and
/// discarded, never reused. Falsified by `disable-frame-check`.
#[test]
fn a_dependency_change_invalidates_the_pending_proposal_and_refuses_stale_citations() {
    let r = run_replay();
    assert_eq!(
        r.revisit("before-change"),
        &[Revisit::Current {
            seq: 4,
            next: Some(KanbanColumn::Plan)
        }]
    );
    assert_eq!(
        r.revisit("after-change"),
        &[Revisit::Invalidated {
            seq: 4,
            why: FrameRefusal::SourceChanged
        }]
    );
    let s = r.step("stale-citation");
    assert_eq!(s.outcome, Outcome::Refused(FrameRefusal::SourceChanged));
    assert_eq!(
        (s.model_requests, s.native_runs),
        (0, 0),
        "refused before anything ran"
    );
    assert_eq!(r.final_revisions, AFTER);
}

/// Each revision that moves is named; a re-seal at equal numbers is still a
/// new frame. The refusal comes from DT64, not from this crate.
#[test]
fn every_moved_revision_is_refused_by_name() {
    let (mut w, mut p) = world();
    let cases = [
        (
            lance_graph_dt64::dr::FrameRevisions {
                relation_map: 9,
                ..BEFORE
            },
            FrameRefusal::MapChanged,
        ),
        (
            lance_graph_dt64::dr::FrameRevisions {
                relation_map: 9,
                coordinates: 9,
                ..BEFORE
            },
            FrameRefusal::CoordinatesChanged,
        ),
        // Re-sealed at the same numbers: still a new frame.
        (
            lance_graph_dt64::dr::FrameRevisions {
                relation_map: 9,
                coordinates: 9,
                ..BEFORE
            },
            FrameRefusal::FrameResealed,
        ),
    ];
    for (to, expect) in cases {
        let held = w.seal();
        w.advance(to);
        let obs = evaluation(
            0,
            KNOWN_CLASS,
            EvidentialEffect::NoIncrease,
            CounterfactualVerdict::NotRun,
            None,
            held,
        );
        assert_eq!(w.resolve(&obs, &mut p), Outcome::Refused(expect));
    }
    assert_eq!(p.stats().requests, 0);
}

/// Claim 4: a novel contradiction recruits exactly one bounded proposal; the
/// proposal is placed as a resident thought (W1..=63), judged by the admitted
/// method, and cannot override the native decision. Falsified by
/// `disable-claim-judgement`.
#[test]
fn a_novel_contradiction_yields_one_bounded_proposal_that_cannot_override() {
    let r = run_replay();
    let s = r.step("novel-contradiction");
    assert_eq!(s.model_requests, 1, "exactly one bounded turn");
    let Outcome::Contradiction {
        native,
        asserted,
        proposal,
    } = &s.outcome
    else {
        panic!("{:?}", s.outcome);
    };
    assert_eq!(*native, Some(KanbanColumn::Plan));
    assert_eq!(*asserted, Some(KanbanColumn::Commit));
    let Proposal::Judged {
        lane,
        claim,
        next,
        claim_held,
    } = proposal
    else {
        panic!("{proposal:?}");
    };
    assert!((1..=63).contains(lane), "a thought lane, never W0");
    assert_eq!(*claim, Some(KanbanColumn::Commit));
    assert_eq!(
        *next,
        Some(KanbanColumn::Plan),
        "the admitted method decides"
    );
    assert!(!claim_held);
    assert_eq!(r.ledger.durable_writes, 0);
    assert_eq!(r.pending_at_end, 0, "nothing left resident, nothing landed");
}

/// Claim 5a: an observation of a class with no admitted behaviour recruits a
/// proposal whose plans are resolved by the store, and refused; nothing runs.
#[test]
fn an_unknown_class_gets_a_proposal_whose_plans_are_refused_by_the_store() {
    let r = run_replay();
    let s = r.step("unknown-class");
    assert_eq!(s.native_runs, 0);
    assert_eq!(s.model_requests, 1);
    assert_eq!(
        s.outcome,
        Outcome::Unresolved {
            why: Unbound::Store(Refusal::UnknownClass(UNKNOWN_CLASS)),
            proposal: Proposal::PlansRefused(vec![PlanRefusal::Store(Refusal::UnknownClass(
                UNKNOWN_CLASS
            ))]),
        }
    );
}

/// Claim 5b: invalid references are refused: another world's frame, another
/// store's method reference, a discarded thought's slot.
#[test]
fn foreign_frames_foreign_references_and_discarded_thoughts_are_refused() {
    let r = run_replay();
    assert_eq!(
        r.step("foreign-frame").outcome,
        Outcome::Refused(FrameRefusal::ForeignFrame)
    );
    // Equal revisions, different store: still foreign.
    let (mut w, mut p) = world();
    let other = FrameStore::new(BEFORE).seal();
    let obs = evaluation(
        1,
        KNOWN_CLASS,
        EvidentialEffect::NoIncrease,
        CounterfactualVerdict::NotRun,
        None,
        other,
    );
    assert_eq!(
        w.resolve(&obs, &mut p),
        Outcome::Refused(FrameRefusal::ForeignFrame)
    );

    // A MethodRef issued by another store is refused at admission.
    let mut elsewhere = BindStore::new();
    register_rubicon(&mut elsewhere, &RubiconView::new()).unwrap();
    let foreign = elsewhere
        .method_ref(KNOWN_CLASS, ROUTE_ON_REVISION)
        .unwrap();
    let verdict = RevisionVerdict {
        effect: EvidentialEffect::NoIncrease,
        counterfactual: CounterfactualVerdict::NotRun,
    };
    assert_eq!(
        run(&w.store, &foreign, KanbanColumn::Evaluation, verdict),
        Err(FlowRefusal::Store(Refusal::ForeignStore {
            class: KNOWN_CLASS
        }))
    );

    // A discarded thought cannot be replayed, even once its slot is reused.
    let obs = evaluation(
        2,
        KNOWN_CLASS,
        EvidentialEffect::IncreaseEligible,
        CounterfactualVerdict::NotRun,
        Some(Some(KanbanColumn::Commit)),
        w.seal(),
    );
    assert!(matches!(
        w.resolve(&obs, &mut p),
        Outcome::Contradiction { .. }
    ));
    let held = w.pending[0].thought.clone();
    w.discard_all();
    let mine = w.store.method_ref(KNOWN_CLASS, ROUTE_ON_REVISION).unwrap();
    let (reused, _) = w.overlay.place(99, None, mine).unwrap();
    assert_eq!(
        reused.slot.lane(),
        held.slot.lane(),
        "same lane, new generation"
    );
    assert!(w.overlay.replay(&held, |_| ()).is_err());
}

/// Claim 6: the world is independent of the model worker. Known observations
/// resolve while the worker is down; a proposal while it is down is
/// `WorkerUnavailable`; after a restart, proposals work again and the world's
/// revision and admitted behaviour are unchanged.
#[test]
fn the_world_survives_worker_termination_and_restart() {
    let r = run_replay();
    let down = r.step("known-while-worker-down");
    assert_eq!(
        down.outcome,
        Outcome::Native {
            next: Some(KanbanColumn::Commit)
        }
    );
    assert_eq!(down.model_requests, 0);
    let Outcome::Contradiction { proposal, .. } =
        &r.step("contradiction-while-worker-down").outcome
    else {
        panic!()
    };
    assert_eq!(*proposal, Proposal::WorkerUnavailable);
    let after = r.step("contradiction-after-restart");
    assert!(matches!(
        &after.outcome,
        Outcome::Contradiction {
            proposal: Proposal::Judged {
                claim_held: false,
                ..
            },
            ..
        }
    ));
    assert_eq!(r.proposer.starts, 2);
    assert_eq!(r.proposer.unavailable, 1);
    assert_eq!(
        r.final_revisions, AFTER,
        "a restart does not reset the world"
    );
}

/// The economics of the fixture, exact: model requests only for the three
/// unresolved/contradicted observations, plus the one refused while down.
#[test]
fn the_replay_is_deterministic_and_its_counts_are_exact() {
    let a = run_replay();
    let b = run_replay();
    let outcomes = |r: &jarvis_cogwitness::fixture::Replay| {
        r.events
            .iter()
            .filter_map(|e| match e {
                jarvis_cogwitness::fixture::Event::Step(s) => Some((s.label, s.outcome.clone())),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(outcomes(&a), outcomes(&b));
    assert_eq!(a.proposer.requests, 4);
    assert_eq!(a.proposer.answered, 3);
    assert_eq!(a.ledger.native_resolutions, 7);
    assert_eq!(a.ledger.native_runs, 10);
    assert_eq!(a.ledger.thoughts_placed, 2);
    assert_eq!(a.ledger.thoughts_discarded, 2);
    assert_eq!(a.ledger.durable_writes, 0);
    let native_only = outcomes(&a)
        .iter()
        .filter(|(_, o)| matches!(o, Outcome::Native { .. }))
        .count();
    assert_eq!(
        native_only, 4,
        "known, repeat, agreeing assertion, known while down"
    );
}
