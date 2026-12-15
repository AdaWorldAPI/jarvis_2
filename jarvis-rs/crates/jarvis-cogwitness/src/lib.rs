//! JARVIS-0 J0/J1: Jarvis as a consumer of the existing resident cognitive
//! seam, headless and deterministic.
//!
//! The whole consumer is one decision taken **before** any prompt is built:
//!
//! ```text
//! observation ──frame check (DT64 FrameStore)──▶ refused: stale / foreign
//!      │
//!      ├─ DT64 resolve(class).methods_on(changed field) has exactly one method
//!      │     └─▶ store-issued MethodRef ──lance_graph_flow::run──▶ Native   (no model)
//!      │            └─ an external assertion disagrees ──▶ Contradiction:
//!      │               one bounded candidate turn ──parse_candidate──▶ thought
//!      │               in a thought-git W lane ──replay(run)──▶ judged, never obeyed
//!      │
//!      └─ no admitted method (unknown class) ──▶ Unresolved:
//!            one bounded microcode turn ──validate_microcode──▶ each plan
//!            resolved by the store; refusals recorded; nothing runs
//! ```
//!
//! What this crate owns: the order of those calls, the fixture and the
//! counters. What it does **not** own: identity, method bindings, frames,
//! thought slots, admission or the transition itself. Those are
//! `lance-graph-dt64`, `lance-graph-thought-git` and `lance-graph-flow`, used
//! through their public API. There is no cache, no map from observation to
//! result and no second store: a repeated observation is recomputed (see
//! GAP-RETAIN in `docs/jarvis-0/`).
//!
//! The proposer is a deterministic MOCK ([`proposer`]); see its module doc.

#[cfg(feature = "fieldview")]
pub mod fieldview;
pub mod fixture;
pub mod living;
pub mod proposer;
#[cfg(feature = "report")]
pub mod report;

use std::time::Instant;

use lance_graph_contract::kanban::KanbanColumn;
use lance_graph_contract::revision::RevisionVerdict;
use lance_graph_dt64::dr::{Frame, FrameRefusal, FrameRevisions, FrameStore};
use lance_graph_dt64::rubicon::{register_rubicon, RubiconView, RUBICON_CLASS, RUBICON_REV};
use lance_graph_dt64::{BindStore, MethodRef, Refusal};
use lance_graph_flow::overlay::{Overlay, Thought};
use lance_graph_flow::{
    method_question, parse_candidate, question, run, validate_microcode, FlowRefusal, Microcode,
    MicrocodeRefusal, ParseRefusal,
};
use lance_graph_thought_git::slots::Eviction;

use proposer::{Answer, Ask, Proposer, Unavailable};

/// One observation, as a sensor reports it. `cites` is the frame the sensor
/// read the world under; only the world's [`FrameStore`] issues frames.
#[derive(Debug, Clone)]
pub struct Observation {
    /// Replay position (for the report only, never identity).
    pub seq: u32,
    /// The class the observation is about.
    pub class: u32,
    /// The field position that changed (DT64 `ON` semantics).
    pub changed: u8,
    pub phase: KanbanColumn,
    pub verdict: RevisionVerdict,
    /// An external party's claim about the next phase, if any
    /// (`Some(None)` = it claims the cycle holds).
    pub asserted: Option<Option<KanbanColumn>>,
    pub cites: Frame,
}

/// What became of one proposal turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proposal {
    /// The candidate was placed as a thought in `lane` (W1..=63), replayed
    /// through the admitted method, and its claim compared with the result.
    Judged {
        lane: u8,
        claim: Option<KanbanColumn>,
        next: Option<KanbanColumn>,
        claim_held: bool,
    },
    /// Microcode plans, each resolved by the store: none ran.
    PlansRefused(Vec<PlanRefusal>),
    Abstained,
    ParseRefused(ParseRefusal),
    MicrocodeRefused(MicrocodeRefusal),
    /// The candidate restated another observation than the one asked about.
    Mismatch,
    /// The model worker was not running, or did not answer in time.
    WorkerUnavailable,
    /// The admitted method refused to run the candidate; its thought was
    /// discarded.
    RunRefused(FlowRefusal),
    /// The candidate's thought was displaced before it could be judged.
    Displaced,
}

/// Why one microcode plan did not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanRefusal {
    /// The store refused to issue or admit a reference.
    Store(Refusal),
    /// The plan names another class than the observation's: a proposal cannot
    /// rebind an observation to another class's behaviour.
    CrossClass { observed: u32, proposed: u32 },
}

/// Why an observation had no admitted native method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unbound {
    /// The store refused the lookup (e.g. an unregistered class).
    Store(Refusal),
    /// The class is registered, but not exactly one method is ON the changed
    /// field (or native resolution is disabled by a control feature).
    NoSingleMethod { class: u32, changed: u8 },
}

/// The outcome of one observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Resolved by the admitted native method. No model was asked.
    Native { next: Option<KanbanColumn> },
    /// Resolved natively, but an external assertion disagrees: one bounded
    /// proposal turn, judged. The world keeps `native`.
    Contradiction {
        native: Option<KanbanColumn>,
        asserted: Option<KanbanColumn>,
        proposal: Proposal,
    },
    /// No admitted method: one bounded proposal turn; nothing executed.
    Unresolved { why: Unbound, proposal: Proposal },
    /// Refused before anything ran (stale or foreign citation).
    Refused(FrameRefusal),
    /// The admitted method could not run.
    FlowRefused(FlowRefusal),
}

impl Outcome {
    /// A short tag for the report.
    #[must_use]
    pub fn tag(&self) -> &'static str {
        match self {
            Outcome::Native { .. } => "native",
            Outcome::Contradiction { .. } => "contradiction",
            Outcome::Unresolved { .. } => "unresolved",
            Outcome::Refused(_) => "refused",
            Outcome::FlowRefused(_) => "flow-refused",
        }
    }
}

/// A proposal thought awaiting a later revisit: its slot (via [`Thought`])
/// and the frame it was judged under. The slot pool is the state.
#[derive(Debug, Clone)]
pub struct Pending {
    pub seq: u32,
    pub thought: Thought,
    pub frame: Frame,
    pub phase: KanbanColumn,
    pub verdict: RevisionVerdict,
}

/// What a revisit of a pending proposal found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revisit {
    /// Still current; replayed (a full recompute) to `next`.
    Current {
        seq: u32,
        next: Option<KanbanColumn>,
    },
    /// Its frame is no longer current: the thought was discarded, not reused.
    Invalidated { seq: u32, why: FrameRefusal },
    /// Its slot was already gone.
    Stale { seq: u32 },
}

/// Operation counters. Counts only; nothing here is evidence or state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ledger {
    /// Observations resolved natively (including those that then contradicted).
    pub native_resolutions: u32,
    /// Calls into `lance_graph_flow::run` (each admits, then runs).
    pub native_runs: u32,
    /// Frame checks performed.
    pub frame_checks: u32,
    /// Thoughts placed in W1..=63.
    pub thoughts_placed: u32,
    /// Thoughts discarded (never landed).
    pub thoughts_discarded: u32,
    /// Pending proposals dropped because the slot pool displaced their
    /// thought (FIFO eviction or squash under pressure).
    pub thoughts_displaced: u32,
    /// Durable writes. Always 0 here: there is no landing path.
    pub durable_writes: u32,
    /// Living Frame projections emitted (an empty one included).
    pub projections: u32,
    /// Living Frame projections refused by currency or policy.
    pub projections_refused: u32,
    /// Field values read for projections: only selected positions are read.
    pub values_read: u32,
}

/// The resident world: owned by the consumer process, independent of any
/// model worker. Every part of it is an owner's type.
pub struct World {
    pub store: BindStore,
    pub view: RubiconView,
    pub frames: FrameStore,
    pub overlay: Overlay,
    /// Handles to live proposal thoughts, never more than the pool's 63
    /// live lanes: an entry whose slot the pool displaced is dropped at the
    /// next placement (the thought-git pool is the state; this is only the
    /// consumer's list of handles into it).
    pub pending: Vec<Pending>,
    pub ledger: Ledger,
}

impl World {
    /// Drop the handles whose thought the pool no longer holds under them.
    fn forget_displaced(&mut self) {
        let overlay = &self.overlay;
        let before = self.pending.len();
        self.pending.retain(|p| overlay.lineage(&p.thought).is_ok());
        self.ledger.thoughts_displaced +=
            u32::try_from(before - self.pending.len()).unwrap_or(u32::MAX);
    }

    /// Discard a live thought whose handle is about to be dropped.
    fn release(&mut self, t: &Thought) {
        if self.overlay.discard(t).is_ok() {
            self.ledger.thoughts_discarded += 1;
        }
    }

    /// A world holding the Rubicon lifecycle (registered by DT64 from its
    /// compiled table) at `revisions`.
    ///
    /// # Panics
    /// If DT64 refuses its own registration.
    #[must_use]
    pub fn new(revisions: FrameRevisions) -> Self {
        let view = RubiconView::new();
        let mut store = BindStore::new();
        register_rubicon(&mut store, &view).expect("DT64 registers its compiled Rubicon table");
        World {
            store,
            view,
            frames: FrameStore::new(revisions),
            overlay: Overlay::new(Eviction::Fifo),
            pending: Vec::new(),
            ledger: Ledger::default(),
        }
    }

    /// The frame a sensor reading the world now would cite.
    #[must_use]
    pub fn seal(&self) -> Frame {
        self.frames.seal()
    }

    /// A dependency of the world changed: re-seal at `revisions`. Every frame
    /// issued before is refused from now on. This is frame-level (coarse)
    /// invalidation: every reference sealed under the old frame is refused,
    /// whether or not the change touched what it depends on. Selective,
    /// dependency-level invalidation is not shown here.
    pub fn advance(&mut self, revisions: FrameRevisions) {
        self.frames.advance(revisions);
    }

    fn check(&mut self, f: &Frame) -> Result<(), FrameRefusal> {
        self.ledger.frame_checks += 1;
        if cfg!(feature = "disable-frame-check") {
            return Ok(());
        }
        self.frames.check(f)
    }

    /// The one admitted method ON `changed` of `class`, as a store-issued
    /// reference. Several methods or none are not "known".
    fn known(&self, class: u32, changed: u8) -> Result<Option<MethodRef>, Refusal> {
        if cfg!(feature = "disable-native-resolution") {
            return Ok(None);
        }
        let resolved = self.store.resolve(&self.view, class, RUBICON_REV)?;
        let mut on = resolved.methods_on(changed);
        match (on.next(), on.next()) {
            (Some(m), None) => self.store.method_ref(class, m.id).map(Some),
            _ => Ok(None),
        }
    }

    fn run(
        &mut self,
        r: &MethodRef,
        phase: KanbanColumn,
        verdict: RevisionVerdict,
    ) -> Result<Option<KanbanColumn>, FlowRefusal> {
        self.ledger.native_runs += 1;
        run(&self.store, r, phase, verdict)
    }

    /// Resolve one observation: native first, a proposer only for what is
    /// unresolved or contradicted.
    pub fn resolve(&mut self, obs: &Observation, proposer: &mut dyn Proposer) -> Outcome {
        if let Err(why) = self.check(&obs.cites) {
            return Outcome::Refused(why);
        }
        let known = match self.known(obs.class, obs.changed) {
            Ok(k) => k,
            Err(refusal) => {
                let proposal = self.ask_plans(obs, proposer);
                return Outcome::Unresolved {
                    why: Unbound::Store(refusal),
                    proposal,
                };
            }
        };
        let Some(mref) = known else {
            // Registered class, but no single admitted method (or native
            // resolution disabled): ask, judge, never obey.
            let proposal = self.ask_candidate(obs, obs.asserted.flatten(), proposer);
            let why = Unbound::NoSingleMethod {
                class: obs.class,
                changed: obs.changed,
            };
            return Outcome::Unresolved { why, proposal };
        };
        let native = match self.run(&mref, obs.phase, obs.verdict) {
            Ok(n) => n,
            Err(e) => return Outcome::FlowRefused(e),
        };
        self.ledger.native_resolutions += 1;
        match obs.asserted {
            Some(asserted) if asserted != native => {
                let proposal = self.ask_candidate(obs, asserted, proposer);
                Outcome::Contradiction {
                    native,
                    asserted,
                    proposal,
                }
            }
            _ => Outcome::Native { next: native },
        }
    }

    /// One bounded candidate turn for `obs`; the candidate is placed as a
    /// thought, replayed through the admitted method and judged.
    fn ask_candidate(
        &mut self,
        obs: &Observation,
        asserted: Option<KanbanColumn>,
        proposer: &mut dyn Proposer,
    ) -> Proposal {
        let mut q = question(obs.phase, obs.verdict);
        q.push_str(&format!(
            "\nasserted: {}",
            asserted.map_or("Hold".to_string(), |c| format!("{c:?}"))
        ));
        let text = match proposer.ask(Ask::Candidate { question: q }) {
            Ok(Answer::Text(t)) => t,
            Ok(Answer::Microcode { .. }) => return Proposal::Mismatch,
            Err(Unavailable::Terminated | Unavailable::TimedOut | Unavailable::Saturated) => {
                return Proposal::WorkerUnavailable
            }
        };
        let c = match parse_candidate(&text) {
            Ok(c) => c,
            Err(e) => return Proposal::ParseRefused(e),
        };
        if c.class != obs.class || c.phase != obs.phase || c.verdict != obs.verdict {
            return Proposal::Mismatch;
        }
        let mref = match self.store.method_ref(c.class, c.method) {
            Ok(r) => r,
            Err(e) => return Proposal::PlansRefused(vec![PlanRefusal::Store(e)]),
        };
        let thought = match self.overlay.place(obs.seq, None, mref) {
            Ok((t, pressure)) => {
                if pressure.is_some() {
                    self.forget_displaced();
                }
                t
            }
            // `place(_, None, _)` branches from main and cannot be stale.
            Err(_) => unreachable!("a branch from main is never stale"),
        };
        self.ledger.thoughts_placed += 1;
        let store = &self.store;
        let replayed = self
            .overlay
            .replay(&thought, |r| run(store, r, c.phase, c.verdict));
        self.ledger.native_runs += 1;
        let next = match replayed {
            Ok(Ok(n)) => n,
            Ok(Err(e)) => {
                // The thought is live but will have no handle: discard it.
                self.release(&thought);
                return Proposal::RunRefused(e);
            }
            // Just placed, so only a displacement in between could stale it;
            // nothing is live to discard.
            Err(_) => return Proposal::Displaced,
        };
        let next = if cfg!(feature = "disable-claim-judgement") {
            c.claim
        } else {
            next
        };
        let lane = thought.slot.lane().index();
        self.pending.push(Pending {
            seq: obs.seq,
            thought,
            frame: obs.cites.clone(),
            phase: c.phase,
            verdict: c.verdict,
        });
        Proposal::Judged {
            lane,
            claim: c.claim,
            next,
            claim_held: c.claim == next,
        }
    }

    /// One bounded microcode turn for an observation with no admitted
    /// method. Each plan is resolved by the store; none runs.
    fn ask_plans(&mut self, obs: &Observation, proposer: &mut dyn Proposer) -> Proposal {
        let catalog: Vec<_> = self
            .store
            .resolve(&self.view, obs.class, RUBICON_REV)
            .map(|r| r.methods.iter().map(|m| (m.id, m.name.clone())).collect())
            .unwrap_or_default();
        let q = method_question(
            "An observation changed a field of this class. Which registered method routes it?",
            obs.class,
            &catalog,
        );
        let (plans, abstain) = match proposer.ask(Ask::Microcode {
            question: q,
            class: obs.class,
        }) {
            Ok(Answer::Microcode { plans, abstain }) => (plans, abstain),
            Ok(Answer::Text(_)) => return Proposal::Mismatch,
            Err(Unavailable::Terminated | Unavailable::TimedOut | Unavailable::Saturated) => {
                return Proposal::WorkerUnavailable
            }
        };
        let borrowed: Vec<(&str, u32)> = plans.iter().map(|(c, m)| (c.as_str(), *m)).collect();
        match validate_microcode(&borrowed, abstain) {
            Err(e) => Proposal::MicrocodeRefused(e),
            Ok(Microcode::Abstain) => Proposal::Abstained,
            Ok(Microcode::Plans(ps)) => Proposal::PlansRefused(
                ps.iter()
                    .filter_map(|p| {
                        if p.class != obs.class {
                            return Some(PlanRefusal::CrossClass {
                                observed: obs.class,
                                proposed: p.class,
                            });
                        }
                        // Issue and admit; a plan the store admits would still
                        // not run here: J0/J1 executes nothing a model chose
                        // for a class without admitted behaviour.
                        match self.store.method_ref(p.class, p.method) {
                            Err(e) => Some(PlanRefusal::Store(e)),
                            Ok(r) => self.store.admit(&r).err().map(PlanRefusal::Store),
                        }
                    })
                    .collect(),
            ),
        }
    }

    /// Revisit every pending proposal: a thought whose frame is no longer
    /// current is discarded (stale reuse is impossible); a current one is
    /// replayed, which recomputes it.
    pub fn revisit_pending(&mut self) -> Vec<Revisit> {
        let pending = std::mem::take(&mut self.pending);
        let mut out = Vec::with_capacity(pending.len());
        for p in pending {
            if let Err(why) = self.check(&p.frame) {
                if self.overlay.discard(&p.thought).is_ok() {
                    self.ledger.thoughts_discarded += 1;
                }
                out.push(Revisit::Invalidated { seq: p.seq, why });
                continue;
            }
            let store = &self.store;
            match self
                .overlay
                .replay(&p.thought, |r| run(store, r, p.phase, p.verdict))
            {
                Ok(Ok(next)) => {
                    self.ledger.native_runs += 1;
                    out.push(Revisit::Current { seq: p.seq, next });
                    self.pending.push(p);
                }
                Ok(Err(_)) => {
                    // Live but no longer runnable: discard, never keep a
                    // live thought without a handle.
                    self.release(&p.thought);
                    out.push(Revisit::Stale { seq: p.seq });
                }
                Err(_) => out.push(Revisit::Stale { seq: p.seq }),
            }
        }
        out
    }

    /// Discard every pending thought. Nothing lands.
    pub fn discard_all(&mut self) {
        for p in std::mem::take(&mut self.pending) {
            if self.overlay.discard(&p.thought).is_ok() {
                self.ledger.thoughts_discarded += 1;
            }
        }
    }
}

/// One timed resolution (latency is reported, never asserted).
#[derive(Debug, Clone)]
pub struct Step {
    pub seq: u32,
    pub label: &'static str,
    pub outcome: Outcome,
    pub nanos: u128,
    /// Proposer requests made during this step.
    pub model_requests: u32,
    /// Native runs during this step.
    pub native_runs: u32,
    /// The observation's class, phase and verdict (for the fieldview).
    pub class: u32,
    pub phase: KanbanColumn,
    pub verdict: RevisionVerdict,
}

/// Resolve `obs` and record counters and latency for it.
pub fn step(
    world: &mut World,
    proposer: &mut dyn Proposer,
    label: &'static str,
    obs: &Observation,
) -> Step {
    let (r0, n0) = (proposer.stats().requests, world.ledger.native_runs);
    let t = Instant::now();
    let outcome = world.resolve(obs, proposer);
    let nanos = t.elapsed().as_nanos();
    Step {
        seq: obs.seq,
        label,
        outcome,
        nanos,
        model_requests: proposer.stats().requests - r0,
        native_runs: world.ledger.native_runs - n0,
        class: obs.class,
        phase: obs.phase,
        verdict: obs.verdict,
    }
}

/// The class the world registers behaviour for.
pub const KNOWN_CLASS: u32 = RUBICON_CLASS;
