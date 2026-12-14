//! The external boundary: the replay, flattened for a read-only WebView
//! panel. Serialization happens here and only here, after the replay has
//! run; nothing in the resolver reads this form back.

use serde::Serialize;

use crate::fixture::{Event, Replay};
use crate::{Outcome, Proposal, Revisit};

#[derive(Debug, Serialize)]
pub struct Row {
    pub kind: &'static str,
    pub label: String,
    pub seq: Option<u32>,
    pub outcome: String,
    /// `native`, `model`, `refused`, or `-` for lifecycle rows.
    pub resolution: &'static str,
    pub model_requests: u32,
    pub native_runs: u32,
    pub nanos: Option<u128>,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct Report {
    /// Always true: this report comes from the deterministic mock proposer.
    pub mock_proposer: bool,
    pub source: &'static str,
    pub lance_graph_rev: String,
    pub rows: Vec<Row>,
    pub final_revisions: [u64; 3],
    pub ledger: [(&'static str, u64); 7],
    pub proposer: [(&'static str, u64); 8],
    pub pending_at_end: usize,
    /// OGAR fieldview cards `(seq, html)`, escaped by askama.
    #[cfg(feature = "fieldview")]
    pub cards: Vec<(u32, String)>,
}

fn resolution(o: &Outcome) -> &'static str {
    match o {
        Outcome::Native { .. } => "native",
        Outcome::Contradiction { .. } | Outcome::Unresolved { .. } => "model",
        Outcome::Refused(_) | Outcome::FlowRefused(_) => "refused",
    }
}

fn detail(o: &Outcome) -> String {
    match o {
        Outcome::Native { next } => format!("next = {next:?}"),
        Outcome::Contradiction {
            native,
            asserted,
            proposal,
        } => format!(
            "native {native:?} vs asserted {asserted:?}; {}",
            prop(proposal)
        ),
        Outcome::Unresolved { why, proposal } => format!("{why:?}; {}", prop(proposal)),
        Outcome::Refused(r) => format!("{r:?}"),
        Outcome::FlowRefused(r) => format!("{r:?}"),
    }
}

fn prop(p: &Proposal) -> String {
    match p {
        Proposal::Judged {
            lane,
            claim,
            next,
            claim_held,
        } => format!(
            "proposal in W{lane}: claim {claim:?}, admitted method gives {next:?}, claim held = {claim_held}"
        ),
        other => format!("proposal: {other:?}"),
    }
}

impl Report {
    /// Flatten `replay`. `lance_graph_rev` is the resolved git revision of
    /// the lance-graph dependency, as the caller read it from Cargo.lock.
    #[must_use]
    pub fn from_replay(replay: &Replay, lance_graph_rev: String) -> Report {
        let rows = replay
            .events
            .iter()
            .map(|e| match e {
                Event::Step(s) => Row {
                    kind: "observation",
                    label: s.label.to_string(),
                    seq: Some(s.seq),
                    outcome: s.outcome.tag().to_string(),
                    resolution: resolution(&s.outcome),
                    model_requests: s.model_requests,
                    native_runs: s.native_runs,
                    nanos: Some(s.nanos),
                    detail: detail(&s.outcome),
                },
                Event::Revisit { label, found } => Row {
                    kind: "revisit",
                    label: (*label).to_string(),
                    seq: None,
                    outcome: found
                        .iter()
                        .map(|r| match r {
                            Revisit::Current { .. } => "current",
                            Revisit::Invalidated { .. } => "invalidated",
                            Revisit::Stale { .. } => "stale",
                        })
                        .collect::<Vec<_>>()
                        .join(","),
                    resolution: "-",
                    model_requests: 0,
                    native_runs: 0,
                    nanos: None,
                    detail: format!("{found:?}"),
                },
                Event::DependencyChanged { from, to } => Row {
                    kind: "world",
                    label: "dependency-changed".into(),
                    seq: None,
                    outcome: "re-sealed".into(),
                    resolution: "-",
                    model_requests: 0,
                    native_runs: 0,
                    nanos: None,
                    detail: format!("{from:?} -> {to:?}"),
                },
                Event::WorkerTerminated | Event::WorkerRestarted => Row {
                    kind: "worker",
                    label: if matches!(e, Event::WorkerTerminated) {
                        "worker-terminated".into()
                    } else {
                        "worker-restarted".into()
                    },
                    seq: None,
                    outcome: "-".into(),
                    resolution: "-",
                    model_requests: 0,
                    native_runs: 0,
                    nanos: None,
                    detail: "the world is not owned by the worker".into(),
                },
            })
            .collect();
        let l = replay.ledger;
        let p = replay.proposer;
        let r = replay.final_revisions;
        Report {
            mock_proposer: true,
            source: "jarvis-cogwitness fixture::run_replay (deterministic; MOCK proposer)",
            lance_graph_rev,
            rows,
            final_revisions: [r.source, r.relation_map, r.coordinates],
            ledger: [
                ("native_resolutions", u64::from(l.native_resolutions)),
                ("native_runs", u64::from(l.native_runs)),
                ("frame_checks", u64::from(l.frame_checks)),
                ("thoughts_placed", u64::from(l.thoughts_placed)),
                ("thoughts_discarded", u64::from(l.thoughts_discarded)),
                ("thoughts_displaced", u64::from(l.thoughts_displaced)),
                ("durable_writes", u64::from(l.durable_writes)),
            ],
            proposer: [
                ("requests", u64::from(p.requests)),
                ("answered", u64::from(p.answered)),
                ("unavailable", u64::from(p.unavailable)),
                ("timed_out", u64::from(p.timed_out)),
                ("saturated", u64::from(p.saturated)),
                ("bytes_out", p.bytes_out),
                ("bytes_in", p.bytes_in),
                ("worker_starts", u64::from(p.starts)),
            ],
            pending_at_end: replay.pending_at_end,
            #[cfg(feature = "fieldview")]
            cards: replay.cards.clone(),
        }
    }

    /// JSON for the panel.
    ///
    /// # Panics
    /// Never for this type (all fields serialize).
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("report serializes")
    }
}
