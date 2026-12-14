# JARVIS-0 · J0/J1 headless witness: results, gaps and gates

> **Corrections since the merge of #1** are in [j1r.md](j1r.md): unbounded pending handles under slot pressure (fixed), a leak on a failed replay (fixed), no time bound on a turn (added), and the concrete proposer type (now a trait).

Crate: `jarvis-rs/crates/jarvis-cogwitness`. It is a standalone workspace, not a member of `jarvis-rs`.

> **The proposer is a deterministic MOCK.** A passing witness shows that Jarvis can sit on the existing consumer seam. It does **not** establish real LLM integration, token savings, attention parity or KV reuse.

## 1. What it composes (nothing new underneath)

```
observation ──DT64 FrameStore::check──▶ Refused(stale/foreign)          [no op, no model]
   ├─ DT64 resolve(class).methods_on(changed) == exactly one
   │     └─ BindStore::method_ref ─▶ lance_graph_flow::run (admit + contract transition) ─▶ Native  [no model]
   │          └─ external assertion ≠ native ─▶ ONE candidate turn ─▶ parse_candidate
   │               ─▶ Overlay::place (thought-git W1..=63) ─▶ Overlay::replay(run) ─▶ judged; native kept
   └─ no admitted method ─▶ ONE microcode turn ─▶ validate_microcode ─▶ each plan: method_ref/admit ─▶ refused
```

- **Dependencies:** `lance-graph-flow`, `lance-graph-dt64`, `lance-graph-contract` and `lance-graph-thought-git` (default features off). All are git `branch = "main"`, floating per EXO-171, with no committed lockfile. The resolved revision for every result below is lance-graph `6d866c728675b6ee89280f05b23c0dbc8ebb643f`.
- **Not used:** `rig`, tokio, the planner and the `land` feature.
- **What the crate owns:** the call order, the replay fixture, the counters and the mock worker. It holds no map from observation to result, no registry, no scheduler and no writer.
- **Where serialization happens:** in the mock transport (text, the genuine model boundary) and in the `report` feature (WebView boundary, after the replay has run). Nothing else serializes.

## 2. Commands (all run in this session)

```bash
rustup toolchain install 1.100.1 --profile minimal -c clippy -c rustfmt   # lance-graph's pinned toolchain (MSRV 1.99)
cd jarvis-rs/crates/jarvis-cogwitness
cargo +1.100.1 test --no-fail-fast                                         # 10 passed (9 witness + 1 headless)
cargo +1.100.1 test --test j1_witness --features disable-native-resolution # red: 8 of 9 fail
cargo +1.100.1 test --test j1_witness --features disable-frame-check       # red: 4 of 9 fail
cargo +1.100.1 test --test j1_witness --features disable-claim-judgement   # red: 2 of 9 fail
cargo +1.100.1 run --release --example economics                           # reported, not gated
cargo +1.100.1 run --features report --example living_frame -- --out <dir> # Living Frame plugin
cargo +1.100.1 clippy --all-targets --all-features -- -D warnings          # clean
cargo +1.100.1 fmt --check                                                 # clean
```

The owner seam's own suite, run from a read-only lance-graph checkout at `6d866c72`:

```bash
cargo +1.100.1 test --manifest-path crates/lance-graph-flow/Cargo.toml     # 22 passed (lib 4, boundary 7, p3 6, p4 5)
```

## 3. Gate verdicts

| # | J0/J1 claim | Verdict | Evidence |
|---|---|---|---|
| 1 | Known observations need no generative call | **OBSERVED** | `known_observations_resolve_natively_with_no_model_call`: all 9 verdicts match an independent oracle (Commit/Plan/Hold all reached), `requests == 0`. The disable control turns it red. |
| 2 | Identical observations avoid recomputation | **REFUSED, named gap** | The seam retains no results: `Overlay::replay` is a full recompute by design. `an_identical_observation_is_recomputed_natively_never_from_a_consumer_cache` pins 1 native run per repeat and 0 model calls. Jarvis does not add a cache (GAP-RETAIN). |
| 3 | A changed dependency invalidates retained state | **OBSERVED** for retained *references*, at **frame level only** (coarse: every reference sealed under the old frame is refused, whether or not the change touched what it depends on). Selective dependency-level invalidation is **not** shown. | The pending proposal is current before `FrameStore::advance` and `Invalidated{SourceChanged}` after; its thought is discarded, not reused. A stale citation is refused with 0 ops. `every_moved_revision_is_refused_by_name` covers Map/Coordinates/Resealed. The disable control turns it red. |
| 4 | A novel contradiction yields a bounded proposal | **OBSERVED** (MOCK) | Exactly 1 turn; the candidate is placed in W1..=63, replayed through the admitted method (Plan) and the claim (Commit) is judged `claim_held = false`. The native decision stands, durable writes 0, pending 0 at the end. The disable control turns it red. |
| 5 | Invalid or unauthorized references are refused | **OBSERVED** | Foreign frame (equal revisions, other store) → `ForeignFrame`; another store's `MethodRef` → `ForeignStore`; a discarded thought stays refused after its lane is reused (new generation); an unknown class's proposed plan → `UnknownClass`, nothing runs. |
| 6 | The world is independent of the model worker | **OBSERVED** (MOCK worker thread) | Worker terminated: known observations still native with 0 requests; a proposal → `WorkerUnavailable`. After a restart proposals work again; revisions (2,1,1) and admitted behaviour are unchanged. |
| — | Headless core has no desktop dependency | **OBSERVED** | `tests/headless.rs` reads `cargo tree --all-features`: no wgpu, wry, winit, glyphon, cpal, tao, gtk, webkit2gtk, portable-pty, reqwest or `jarvis-*`. |
| — | Real LLM, tokens, KV or attention parity | **UNVERIFIED / not attempted** | No API spend in J0/J1, by design. |

## 4. Measured economics (release, `examples/economics.rs`; reported, not gated)

| Path | p50 | p90 | p99 | allocs/op | bytes/op | model requests |
|---|---|---|---|---|---|---|
| known (native) | 239 ns | 255 ns | 395 ns | 0.0 | 0 | 0 / 10 000 |
| known + agreeing assertion | 224 ns | 248 ns | 350 ns | 0.0 | 0 | 0 / 10 000 |
| stale citation (refused) | 57 ns | — | 78 ns | — | — | 0 |
| contradiction (1 MOCK turn) | 26.3 µs | 32.7 µs | 94.7 µs | 14.0 | 4 167 | 2 000 / 2 000 |

- **Cold:** `World::new` (DT64 registration of the compiled Rubicon table) costs 16.5 µs and 29 allocations. Spawning the mock worker thread costs 55.3 µs. The full fixture (cold world and worker, 10 observations, 2 revisits, worker restart) takes 1 188 µs.
- **RSS:** 2 404 kB at start, 3 180 kB at the end. This is a fixture world: one registered class and a slot pool. It is **not** a populated resident world, and says nothing about residency at scale.
- **Max outliers:** 314 µs on the first iteration, which is a cold-page effect.
- **The mock-turn cost** is a thread round trip plus question text (about 500 bytes). It says nothing about a model.

Fixture counters from the 10 observations: 7 native resolutions, 10 native runs, 12 frame checks, 2 thoughts placed and 2 discarded, **0 durable writes**. The proposer saw 4 requests: 3 answered, 1 unavailable, 1 986 bytes out, 316 bytes in, and 2 worker starts.

Falsification checks:

| Risk | Check |
|---|---|
| Hidden model calls on known paths | `requests` is counted on the handle side, before any send. |
| Stale reuse | revisit after `advance` is `Invalidated`, never `Current`. |
| Wrong-basis admission | `ForeignFrame`, `ForeignStore`, and a stale slot after reuse. |
| Desktop-dependent core | `tests/headless.rs`. |
| Unauthorized execution | an unknown class's plans never run, and nothing lands. |
| Hidden serialization | the resolver has no serde dependency; `report` is feature-gated. |
| Semantic-to-numerical equivalence | not claimed. |

## 5. Named gaps and refusals

| Id | Gap | Owner / issue | Smallest consumer requirement |
|---|---|---|---|
| GAP-RETAIN | There is no retained-derivation currency at the consumer seam. `Overlay` holds an address and a `MethodRef`, never a result, and replay recomputes. | LG-COG-001 / thought-git (EXO-555, EXO-510) | A source-backed answer: is retained-result reuse intended at this seam? If yes, the owner API that returns a result together with the currency token it is valid under. Jarvis will not cache in its place. |
| GAP-INTAKE | Jarvis's assistant input is free text (`assistant_task.rs:33-39`). No typed observation class exists for terminal, pane or desktop events, and mapping text to a registered class would itself need a model or a shadow registry. | DT64 / ClassView registration (EXO-555); OGAR vocabulary | Which owner registers a consumer's observation classes (`BindStore::register` with a ClassView), and through which existing vocabulary. Until then the witness is **not** wired into `assistant_task`, and the Claude path stays the unchanged baseline. |
| GAP-RUN | `lance_graph_flow::run` and `judge` execute only the Rubicon word; P3 runs other methods only through a lab dev-dependency. | LG-COG-001 (EXO-547 / EXO-555) | The supported general admitted-method runner for a consumer, or a confirmation that the Rubicon word is the only admitted consumer behaviour today. |
| GAP-DIRTY | The `BatchWriter` cast feed has no production read side, and the planner pulls a sibling `../../../ndarray` path dependency, so a git consumer cannot build it. | EXO-583 / EXO-578 | A consumer-buildable cast read side. Touched-vs-changed stays open. |
| GAP-KV | Exact K/V continuation is not exposed: the cache is private, `generate()` resets, and there are no positions or identity. | D-NAM / ndarray (EXO-152) | Model, weights, token-prefix, position, precision and generation identity, plus invalidation, on an engine API, and a parity witness against full prefill. |
| GAP-A2UI | **Corrected in J1-P** ([j1p.md](j1p.md) §3): the claim "the thin client is wasm" was too strong. OGAR `ogar-render-askama::render_field_view` is a plain native function that returns escaped HTML, and a2ui-wasm `FieldviewClient` is a native rlib with wasm behind a feature. What remains missing is live transport into the plugin, and `NodeDelta` values wider than one byte. | A2UI owner (EXO-515 / EXO-543) | A read-only `NodeDelta` path without a crypto session, and values wider than u8 per field. |
| GAP-CE64 | Admitted activation and maturation readers are not consumed. The EXO-146 request has no reply, and the legacy 50..52 bits are refused as input. | EXO-146 | As requested on EXO-146. |
| GAP-TOOLCHAIN | lance-graph needs rustc ≥ 1.99 (pinned 1.100.1), while the Jarvis CI tracks `stable`. The witness is not in the Jarvis CI. | Jarvis maintainers | A CI job for `--manifest-path jarvis-rs/crates/jarvis-cogwitness/Cargo.toml` on 1.100.1 (PROPOSED, not added here). |

**Owner replies:** the requests posted at 06:31 UTC on EXO-555, EXO-152, EXO-515 and EXO-146 had **no replies** when this PR was written. Every owner-side statement above is graded from source reads, not owner confirmation.

## 6. Proposed reusable composition boundary (PROPOSED)

The reusable part is the decision before any prompt is built, and it needs no Jarvis type:

```text
World { BindStore, FrameStore, Overlay }                     // all owner types
resolve(&mut World, &Observation, &mut dyn Proposer) -> Outcome
Outcome = Native | Contradiction{proposal judged} | Unresolved{plans refused} | Refused(frame) | FlowRefused
Proposer = one bounded cold turn (text or microcode), replaceable, lifetime ≠ World
           (since J1-R: the two-method trait `proposer::Proposer`; in J0/J1 the code
            took the concrete mock handle, which the description above overstated)
```

- **Consumers:** ada-rs, Poltergeist, simulated agents, MedCare and enterprise apps would each supply an *intake* (typed observations citing store-issued frames) and a *proposer transport* (Rig, Claude, Gemini, mock). They would never supply a store, cache or runner.
- **Where it should live:** if the owners agree, this composition belongs beside `lance-graph-flow` (owner space), not in Jarvis. Jarvis would keep only its two adapters: the intake at `chat.rs:77-81` / `assistant_task.rs:33-39`, once GAP-INTAKE is answered, and the read-only panel.
- **This PR moves nothing.** It proposes only.

## 7. Living Frame (read-only)

- **What it is:** `plugin/living-frame/` (`plugin.toml`, `index.html`). `examples/living_frame.rs` runs the replay and writes `report.js` next to them in an explicit `--out` directory, which is then copied to `~/.config/jarvis/plugins/living-frame/`. This uses Jarvis's existing local-plugin mechanism.
- **What it does not touch:** no IPC kind, no `jarvis-app` change and no renderer change.
- **What it shows:** world revisions, admitted vs refused observations, native resolution vs model invocation, the proposal and its judgement, invalidation on revisit, worker lifecycle and the counters. All of it comes from an actual run.
- **What it does not show:** an attention aperture (none is exposed, GAP-CE64 / GAP-KV) and live updates (there is no subscribe IPC). Without `report.js` it says so and shows nothing simulated.
- **Not verified:** the panel was not opened inside a running Jarvis in this session (no display). It was checked only as static files.

## 8. Subsequent gates (registered, not claimed)

| Gate | Content |
|---|---|
| **J2** | Native known-event vs novelty differential over a real resident world (XLOG Cube / Codegraph view, EXO-547 P1 continuation), with dependency invalidation and stale-state controls. Needs GAP-INTAKE and GAP-RUN. |
| **J3** | Exact attention/KV continuation: full attention vs native applicable-context attention at matched model, precision and input. A *separate* experiment for graph-selected semantic attention against task-quality oracles. Needs GAP-KV. |
| **J4** | Authorized effects, lifecycle and recovery through `commit_via` / OGAR `ActionInvocation` / graph-flow durable continuation (EXO-291, EXO-552). |
| **J5** | A second, non-conversational consumer on the same composition, unchanged; a deterministic simulated environment before Minecraft. |
| **J6** | Realtime audio, using `RealtimeSession` / `InterruptionDetection::Manual` contracts as references only (§4 of census.md). |
| **J7** | Endogenous attention, Pregel propagation (EXO-585), curiosity and goal continuation, under the cognitive owners' contracts. |
