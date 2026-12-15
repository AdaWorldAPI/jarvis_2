# JARVIS-0: Jarvis as the first desktop consumer of the resident cognitive fabric

Coordination index: **EXO-617** (Linear, lance-graph · Agent2Agent Board). This directory is technical evidence, not a second architectural authority.

**Thesis under test.** The model is a bounded proposer of *unresolved* deltas. Resident state, admission and currency decide whether a model is needed at all, before any prompt is built. Jarvis consumes that cognitive architecture; it does not own it.

| Document | Content |
|---|---|
| [census.md](census.md) | Upstream build/test baseline; Jarvis call-site census (where the model is invoked and context assembled); existing native capability mapping; the three kinds of delta; ADK-Rust / VTCode harvest classification |
| [j1s1.md](j1s1.md) | J1-S1: one state transition, native with no model, projected incrementally to several consumers (Changed ∩ Interest ∩ Permitted), each admitted independently; gaps worked around and owner questions |
| [j1s.md](j1s.md) | J1-S0: focus events only on change, bounded outstanding proposer work, disable-control CI that a build failure cannot satisfy; owner requests for perception vocabulary, subscriptions and projection |
| [j1p.md](j1p.md) | J1-P: pane lifecycle and focus published on the existing EventBus; Living Frame in the report-rs cockpit shell |
| [j1r.md](j1r.md) | J1-R: review corrections to the witness, the structured-perception census (GAP-INTAKE revisited), the witness CI job, and the project-settings proposal |
| [witness.md](witness.md) | The J0/J1 headless replay witness: commands, per-gate verdicts, measured economics, falsification controls, named gaps with the smallest owner request, the proposed reusable boundary, the Living Frame panel, and gates J2–J7 |

## One-screen summary

- **Baseline:** `jarvis-rs` at `0717d7eb` builds and passes **637 / 637** tests on Linux, once the CI's system packages are installed. The Claude path is untouched and stays the differential baseline.
- **Seam used:** `lance-graph-flow` (LG-COG-001 P2/P4) over DT64 `BindStore` / `FrameStore` and thought-git `SlotPool`, at lance-graph `6d866c72`. No new store, cache, registry, runner or scheduler.
- **What the witness shows** (deterministic **MOCK** proposer):
  - Known observations: **0** model calls, native p50 **239 ns**, **0** allocations.
  - Contradictions: **1** bounded proposal, judged and never obeyed.
  - Stale and foreign references: refused before anything runs.
  - Pending proposals: invalidated after a dependency change.
  - The world: survives the model worker's death and restart.
  - Three disable controls each turn the suite red.
- **Refused or open:**
  - Retained-result reuse (GAP-RETAIN).
  - Typed intake from Jarvis's free-text assistant path (GAP-INTAKE). The witness is therefore not wired into `assistant_task`.
  - General admitted runner (GAP-RUN), cast feed (GAP-DIRTY), exact KV continuation (GAP-KV), A2UI thin-client surface (GAP-A2UI), CE64 readers (GAP-CE64).
  - No owner replies had arrived when this was written.
- **Not established:** real LLM integration, token savings, attention or KV parity, durable replay.

Stop condition: draft PR only, no merge.
