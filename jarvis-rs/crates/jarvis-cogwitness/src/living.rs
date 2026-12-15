//! J1-S1: one resident state transition, continued natively, projected
//! incrementally to several consumers, each admitted independently. No model
//! is asked.
//!
//! ```text
//! Record ─observation─▶ World::transition
//!   frame check ─▶ DT64 admitted method ─▶ lance_graph_flow::run   (native)
//!   Touched = sensor write set ∪ MethodBinding::writes()           (DT64)
//!   Changed = the Touched positions whose value actually differs
//!
//! Transition ─▶ World::project(consumer)        (once per consumer)
//!   1. currency      FrameStore::check(transition.frame)            (DT64)
//!   2. Permitted     authorize_scoped(..).visible_fields()          (lance-graph-rbac)
//!   3. Interest      SubscriptionTable::notify, one position at a time (contract)
//!   4. selection     Changed ∩ Interest ∩ Permitted                 (WideFieldMask)
//!   5. rows          Resolved::field_view(selection), values read only here
//! ```
//!
//! "One state. Multiple interests. Independent admissibility." The
//! transition is computed once; each consumer's projection is a pure function
//! of it, its own interest and its own grant, so one consumer's refusal
//! cannot change another's result.
//!
//! What this module owns: the order of those calls and the value text per
//! field position. It holds no subscription, grant, basis or frame of its
//! own: those are the owners' types, passed in. Field selection follows the
//! PROPOSED three-plane reading on EXO-583 (Touched / Changed / Interest, with
//! authorization before projection); row selection is out of scope here (one
//! row per transition, as in a2ui-rs PR #100).
//!
//! Notes (see `docs/jarvis-0/j1s1.md`):
//! - Interest is selected with `SubscriptionTable::notify`, once per changed
//!   position: `fires` is one intersection plus an emptiness check, so this
//!   is mask algebra, not a workaround. No accessor is asked for.
//! - A role's field projection is grant data supplied by the `ClassRbac`
//!   impl (intended: OGAR's `OgarClassView`, EXO-620 Q3). The reference
//!   `ClassGrants` does not supply it, so the tests use a fixture policy.
//! - The intersections here are hand-written over `WideFieldMask`, not
//!   lowered through Quack to a `mask_risc::Program` (UNVERIFIED whether
//!   Quack expresses a per-subscriber intersection).

use lance_graph_contract::class_view::WideFieldMask;
use lance_graph_contract::kanban::KanbanColumn;
use lance_graph_contract::property::PrefetchDepth;
use lance_graph_contract::rbac::{ClassRbac, Operation};
use lance_graph_contract::revision::RevisionVerdict;
use lance_graph_contract::standing_mask::{SubscriberId, SubscriptionTable};
use lance_graph_dt64::dr::{Frame, FrameRefusal};
use lance_graph_dt64::rubicon::{COUNTERFACTUAL, EFFECT, NEXT_PHASE, PHASE, RUBICON_REV};
use lance_graph_rbac::access::AccessDecision;
use lance_graph_rbac::authorize::authorize_scoped;

use crate::proposer::Proposer;
use crate::{Observation, Outcome, World};

/// The value text of one Rubicon field position, or `None` if the position
/// holds no value (an unresolved next phase, or a position outside the
/// Rubicon basis). `next` is `Some(None)` when the cycle holds.
#[must_use]
pub fn field_text(
    phase: KanbanColumn,
    verdict: RevisionVerdict,
    next: Option<Option<KanbanColumn>>,
    pos: u8,
) -> Option<String> {
    Some(match pos {
        PHASE => format!("{phase:?}"),
        EFFECT => format!("{:?}", verdict.effect),
        COUNTERFACTUAL => format!("{:?}", verdict.counterfactual),
        NEXT_PHASE => match next? {
            Some(c) => format!("{c:?}"),
            None => "Hold".to_string(),
        },
        _ => return None,
    })
}

/// The resident state of one Rubicon row, as the consumer holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    pub phase: KanbanColumn,
    pub verdict: RevisionVerdict,
    /// The resolved next phase: `None` until resolved, `Some(None)` = hold.
    pub next: Option<Option<KanbanColumn>>,
}

impl Record {
    /// The value text at `pos` (see [`field_text`]).
    #[must_use]
    pub fn value(&self, pos: u8) -> Option<String> {
        field_text(self.phase, self.verdict, self.next, pos)
    }
}

/// The sensor's write set: an observation restates the whole input row
/// (phase, effect, counterfactual), whether or not each value moved.
#[must_use]
pub fn sensor_writes() -> WideFieldMask {
    WideFieldMask::from_positions(&[PHASE, EFFECT, COUNTERFACTUAL])
}

/// One state transition, computed once and shared by every consumer.
#[derive(Debug, Clone)]
pub struct Transition {
    pub class: u32,
    /// The frame the transition was taken under; every projection checks it.
    pub frame: Frame,
    pub before: Record,
    pub after: Record,
    /// Every position written: the sensor's write set and, when the admitted
    /// method ran, its write set.
    pub touched: WideFieldMask,
    /// The touched positions whose value text differs between `before` and
    /// `after` (EXO-578: an actual change, not a write).
    pub changed: WideFieldMask,
    pub outcome: Outcome,
}

/// One projected field, addressed by the registered basis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldUpdate {
    pub position: u8,
    pub label: String,
    pub predicate: String,
    pub value: String,
}

/// A consumer of the Living Frame: who it is to the subscription table and
/// who it is to the policy.
#[derive(Debug, Clone, Copy)]
pub struct Consumer {
    pub id: SubscriberId,
    pub actor: &'static str,
}

/// Why a projection was refused. Nothing was read for a refused projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionRefusal {
    /// The transition's frame is no longer current.
    Frame(FrameRefusal),
    /// The policy does not let the consumer read the class.
    Unauthorized(&'static str),
    /// The class has no registered basis in the world's store.
    NoBasis,
    /// A selected position had no value (never silently skipped).
    ValueUnavailable(u8),
}

impl World {
    /// Apply `obs` to `before`: one native transition. The proposer is passed
    /// only so the resolver's contract stays the same; on the native path it
    /// is never asked, which the caller can check with its counters.
    pub fn transition(
        &mut self,
        before: Record,
        obs: &Observation,
        proposer: &mut dyn Proposer,
    ) -> Transition {
        let outcome = self.resolve(obs, proposer);
        let (after, touched) = match &outcome {
            Outcome::Native { next } | Outcome::Contradiction { native: next, .. } => {
                let writes = self
                    .known(obs.class, obs.changed)
                    .ok()
                    .flatten()
                    .and_then(|r| self.store.admit(&r).ok().map(|b| b.writes()))
                    .unwrap_or(WideFieldMask::EMPTY);
                let after = Record {
                    phase: obs.phase,
                    verdict: obs.verdict,
                    next: Some(*next),
                };
                (after, sensor_writes().union(&writes))
            }
            // The input row was written; no method ran, so the resolved next
            // phase is unknown, not kept.
            Outcome::Unresolved { .. } | Outcome::FlowRefused(_) => {
                let after = Record {
                    phase: obs.phase,
                    verdict: obs.verdict,
                    next: None,
                };
                (after, sensor_writes())
            }
            // Refused before anything was written.
            Outcome::Refused(_) => (before, WideFieldMask::EMPTY),
        };
        let changed: Vec<u8> = (0..=u8::MAX)
            .filter(|&p| touched.has(p) && before.value(p) != after.value(p))
            .collect();
        Transition {
            class: obs.class,
            frame: obs.cites.clone(),
            before,
            after,
            touched,
            changed: WideFieldMask::from_positions(&changed),
            outcome,
        }
    }

    /// Project `t` for one consumer: currency, then authorization, then
    /// interest, then the values of the selected positions only. An empty
    /// result means nothing this consumer may see and wants has changed.
    pub fn project<K: Copy + Eq>(
        &mut self,
        t: &Transition,
        subscriptions: &SubscriptionTable<K>,
        key: K,
        policy: &impl ClassRbac,
        consumer: Consumer,
    ) -> Result<Vec<FieldUpdate>, ProjectionRefusal> {
        if let Err(why) = self.check(&t.frame) {
            self.ledger.projections_refused += 1;
            return Err(ProjectionRefusal::Frame(why));
        }
        let decision = authorize_scoped(
            policy,
            consumer.actor,
            t.class,
            Operation::Read {
                depth: PrefetchDepth::Detail,
            },
        );
        if let AccessDecision::Deny { reason } | AccessDecision::Escalate { reason } =
            decision.decision
        {
            self.ledger.projections_refused += 1;
            return Err(ProjectionRefusal::Unauthorized(reason));
        }
        let permitted = decision.visible_fields();
        let candidates = t.changed.intersect(&permitted);
        let wanted: Vec<u8> = (0..=u8::MAX)
            .filter(|&p| candidates.has(p))
            .filter(|&p| {
                subscriptions
                    .notify(key, &WideFieldMask::from_positions(&[p]))
                    .contains(&consumer.id)
            })
            .collect();
        let selected = WideFieldMask::from_positions(&wanted);
        let resolved = self
            .store
            .resolve(&self.view, t.class, RUBICON_REV)
            .map_err(|_| ProjectionRefusal::NoBasis)?;
        let mut out = Vec::with_capacity(wanted.len());
        for row in resolved.field_view(&selected) {
            self.ledger.values_read += 1;
            let value = t
                .after
                .value(row.position)
                .ok_or(ProjectionRefusal::ValueUnavailable(row.position))?;
            out.push(FieldUpdate {
                position: row.position,
                label: row.label.to_string(),
                predicate: row.predicate.to_string(),
                value,
            });
        }
        self.ledger.projections += 1;
        Ok(out)
    }
}
