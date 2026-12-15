//! J1-S1: one state transition, continued natively with no model, projected
//! incrementally to several consumers, each admitted independently.
//!
//! The policy below is a test FIXTURE implementing the owner trait
//! `ClassRbac`; the owner kernel `authorize_scoped` decides with it. The
//! intended production impl is OGAR's `OgarClassView` (EXO-620 Q3).

use lance_graph_contract::class_view::{FieldMask, WideFieldMask};
use lance_graph_contract::kanban::KanbanColumn::{self, Commit, Evaluation, Plan};
use lance_graph_contract::property::PrefetchDepth;
use lance_graph_contract::rbac::{ActorId, ClassId, ClassRbac, Operation, RoleId};
use lance_graph_contract::revision::{
    CounterfactualVerdict::{self, Dispensable, Necessary, NotRun},
    EvidentialEffect::{self, IncreaseEligible, NoIncrease},
    RevisionVerdict,
};
use lance_graph_contract::standing_mask::{SubscriberId, SubscriptionTable};
use lance_graph_dt64::dr::FrameRefusal;
use lance_graph_dt64::rubicon::{COUNTERFACTUAL, EFFECT, NEXT_PHASE, PHASE, RUBICON_FIELDS};
use lance_graph_rbac::permission::PermissionSpec;

use jarvis_cogwitness::fixture::{evaluation, AFTER, BEFORE};
use jarvis_cogwitness::living::{Consumer, FieldUpdate, ProjectionRefusal, Record, Transition};
use jarvis_cogwitness::proposer::{NoModel, Proposer};
use jarvis_cogwitness::{Outcome, World, KNOWN_CLASS};

/// FIXTURE policy: actor → roles, (role, class) → grant with a field
/// projection. Default-deny.
struct Policy {
    actors: Vec<(&'static str, Vec<RoleId>)>,
    grants: Vec<(RoleId, ClassId, PermissionSpec)>,
}

impl Policy {
    fn grant(&self, role: RoleId, class: ClassId) -> Option<&PermissionSpec> {
        self.grants
            .iter()
            .find(|(r, c, _)| *r == role && *c == class)
            .map(|(_, _, g)| g)
    }
}

impl ClassRbac for Policy {
    fn actor_roles(&self, actor: ActorId<'_>) -> &[RoleId] {
        self.actors
            .iter()
            .find(|(a, _)| *a == actor)
            .map_or(&[], |(_, r)| r.as_slice())
    }
    fn grant_permits(&self, role: RoleId, class: ClassId, op: &Operation<'_>) -> bool {
        self.grant(role, class).is_some_and(|g| match op {
            Operation::Read { depth } => g.can_read_at(*depth),
            Operation::Write { predicate } => g.can_write(predicate),
            Operation::Act { action } => g.can_act(action),
        })
    }
    fn field_mask(&self, role: RoleId, class: ClassId) -> WideFieldMask {
        self.grant(role, class)
            .map_or(WideFieldMask::EMPTY, |g| WideFieldMask::from(g.projection))
    }
}

const OPERATOR: Consumer = Consumer {
    id: SubscriberId(1),
    actor: "operator",
};
const AUDITOR: Consumer = Consumer {
    id: SubscriberId(2),
    actor: "auditor",
};
const GUEST: Consumer = Consumer {
    id: SubscriberId(3),
    actor: "guest",
};
const VIEWER: Consumer = Consumer {
    id: SubscriberId(4),
    actor: "viewer",
};
const ALL: [Consumer; 4] = [OPERATOR, AUDITOR, GUEST, VIEWER];

fn policy() -> Policy {
    Policy {
        actors: vec![
            ("operator", vec!["operator"]),
            ("auditor", vec!["auditor"]),
            ("viewer", vec!["viewer"]),
        ],
        grants: vec![
            (
                "operator",
                KNOWN_CLASS,
                PermissionSpec::full("rubicon", &[], &[]),
            ),
            (
                "auditor",
                KNOWN_CLASS,
                PermissionSpec::read_at("rubicon", PrefetchDepth::Detail)
                    .with_projection(FieldMask::from_positions(&[EFFECT, COUNTERFACTUAL])),
            ),
            // Identity depth only: a Detail read is refused.
            ("viewer", KNOWN_CLASS, PermissionSpec::read_only("rubicon")),
        ],
    }
}

fn subscriptions() -> SubscriptionTable<u32> {
    let mut t = SubscriptionTable::new();
    let every = WideFieldMask::from_positions(&[PHASE, EFFECT, COUNTERFACTUAL, NEXT_PHASE]);
    t.subscribe(
        OPERATOR.id,
        KNOWN_CLASS,
        WideFieldMask::from_positions(&[PHASE, NEXT_PHASE]),
    );
    t.subscribe(
        AUDITOR.id,
        KNOWN_CLASS,
        WideFieldMask::from_positions(&[EFFECT, COUNTERFACTUAL, NEXT_PHASE]),
    );
    t.subscribe(GUEST.id, KNOWN_CLASS, every.clone());
    t.subscribe(VIEWER.id, KNOWN_CLASS, every);
    t
}

fn record(e: EvidentialEffect, cf: CounterfactualVerdict, next: Option<KanbanColumn>) -> Record {
    Record {
        phase: Evaluation,
        verdict: RevisionVerdict {
            effect: e,
            counterfactual: cf,
        },
        next: Some(next),
    }
}

fn positions(m: &WideFieldMask) -> Vec<u8> {
    (0..=u8::MAX).filter(|&p| m.has(p)).collect()
}

/// One transition from `before` to the observation `(e, cf)`, natively.
fn transition(
    before: Record,
    e: EvidentialEffect,
    cf: CounterfactualVerdict,
) -> (World, Transition, NoModel) {
    let mut w = World::new(BEFORE);
    let mut model = NoModel::default();
    let obs = evaluation(1, KNOWN_CLASS, e, cf, None, w.seal());
    let t = w.transition(before, &obs, &mut model);
    (w, t, model)
}

type Projected = Result<Vec<FieldUpdate>, ProjectionRefusal>;

fn project_all(w: &mut World, t: &Transition, order: &[Consumer]) -> Vec<(u64, Projected)> {
    let (subs, pol) = (subscriptions(), policy());
    let mut out: Vec<_> = order
        .iter()
        .map(|&c| (c.id.0, w.project(t, &subs, KNOWN_CLASS, &pol, c)))
        .collect();
    out.sort_by_key(|(id, _)| *id);
    out
}

fn shown(r: &Projected) -> Vec<(u8, String)> {
    r.as_ref()
        .expect("projected")
        .iter()
        .map(|u| (u.position, u.value.clone()))
        .collect()
}

#[test]
fn one_transition_is_native_and_separates_touched_from_changed() {
    let before = record(NoIncrease, Necessary, Some(Plan));
    let (w, t, model) = transition(before, IncreaseEligible, Necessary);
    assert_eq!(t.outcome, Outcome::Native { next: Some(Commit) });
    assert_eq!(model.stats().requests, 0, "no model on the native path");
    assert_eq!(w.ledger.native_runs, 1);
    assert_eq!(
        t.after.next,
        Some(Some(Commit)),
        "the continuation is native"
    );
    // Sensor writes the input row; DT64's admitted method writes next_phase.
    assert_eq!(
        positions(&t.touched),
        [PHASE, EFFECT, COUNTERFACTUAL, NEXT_PHASE]
    );
    // Only effect and next_phase moved.
    assert_eq!(positions(&t.changed), [EFFECT, NEXT_PHASE]);
    assert!(t.changed.is_subset_of(&t.touched));
}

#[test]
fn each_consumer_sees_changed_and_wanted_and_permitted_only() {
    let before = record(NoIncrease, Necessary, Some(Plan));
    let (mut w, t, _) = transition(before, IncreaseEligible, Necessary);
    let got = project_all(&mut w, &t, &ALL);
    // operator: wants phase+next, may see all; phase did not change.
    assert_eq!(shown(&got[0].1), [(NEXT_PHASE, "Commit".to_string())]);
    // auditor: wants effect, cf, next; may see effect+cf only.
    assert_eq!(shown(&got[1].1), [(EFFECT, "IncreaseEligible".to_string())]);
    // guest: no role. viewer: may not read at Detail depth.
    assert_eq!(
        got[2].1,
        Err(ProjectionRefusal::Unauthorized("unknown role"))
    );
    assert_eq!(
        got[3].1,
        Err(ProjectionRefusal::Unauthorized("insufficient read depth"))
    );
    // Values were read for the two selected positions only.
    assert_eq!(w.ledger.values_read, 2);
    assert_eq!(w.ledger.projections, 2);
    assert_eq!(w.ledger.projections_refused, 2);
}

#[test]
fn admissibility_is_independent_of_order_and_of_other_consumers() {
    let before = record(NoIncrease, Necessary, Some(Plan));
    let (mut a, t, _) = transition(before, IncreaseEligible, Necessary);
    let forward = project_all(&mut a, &t, &ALL);
    let mut reversed = ALL;
    reversed.reverse();
    let (mut b, t2, _) = transition(before, IncreaseEligible, Necessary);
    let backward = project_all(&mut b, &t2, &reversed);
    assert_eq!(forward, backward);
    // Alone, the operator gets what it got next to refused consumers.
    let (mut c, t3, _) = transition(before, IncreaseEligible, Necessary);
    let alone = project_all(&mut c, &t3, &[OPERATOR]);
    assert_eq!(alone[0], forward[0]);
}

#[test]
fn a_write_that_changes_nothing_is_not_projected() {
    // The method rewrites next_phase with the same value; only cf moved.
    let before = record(IncreaseEligible, Dispensable, Some(Plan));
    let (mut w, t, _) = transition(before, IncreaseEligible, NotRun);
    assert!(t.touched.has(NEXT_PHASE));
    assert_eq!(positions(&t.changed), [COUNTERFACTUAL]);
    let got = project_all(&mut w, &t, &[OPERATOR, AUDITOR]);
    assert_eq!(shown(&got[0].1), [], "operator: nothing it wants changed");
    assert_eq!(shown(&got[1].1), [(COUNTERFACTUAL, "NotRun".to_string())]);
    assert_eq!(w.ledger.values_read, 1);

    // An identical restatement: touched, nothing changed, nothing read.
    let same = record(IncreaseEligible, Necessary, Some(Commit));
    let (mut w, t, _) = transition(same, IncreaseEligible, Necessary);
    assert!(!t.touched.is_empty());
    assert!(t.changed.is_empty());
    let got = project_all(&mut w, &t, &[OPERATOR, AUDITOR]);
    assert!(got.iter().all(|(_, r)| r.as_ref().is_ok_and(Vec::is_empty)));
    assert_eq!(w.ledger.values_read, 0);
}

#[test]
fn a_transition_from_an_older_frame_is_refused_before_policy_or_values() {
    let before = record(NoIncrease, Necessary, Some(Plan));
    let (mut w, t, _) = transition(before, IncreaseEligible, Necessary);
    w.advance(AFTER);
    let got = project_all(&mut w, &t, &ALL);
    for (_, r) in &got {
        assert_eq!(
            *r,
            Err(ProjectionRefusal::Frame(FrameRefusal::SourceChanged)),
            "currency first, for every consumer, the unauthorized included"
        );
    }
    assert_eq!(w.ledger.values_read, 0);
    assert_eq!(w.ledger.projections, 0);
}

#[test]
fn projected_fields_are_addressed_by_the_registered_basis() {
    let before = record(NoIncrease, Dispensable, None);
    let (mut w, t, _) = transition(before, IncreaseEligible, Necessary);
    let got = project_all(&mut w, &t, &[OPERATOR]);
    let updates = got[0].1.as_ref().expect("projected");
    assert!(!updates.is_empty());
    for u in updates {
        assert_eq!(u.label, RUBICON_FIELDS[usize::from(u.position)]);
        assert!(!u.predicate.is_empty());
    }
}
