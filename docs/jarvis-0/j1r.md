# JARVIS-0 · J1-R: review corrections, structured perception, repeatable evidence

Coordination: EXO-617. This slice follows the merge of AdaWorldAPI/jarvis#1 (`aed16624`). It corrects the witness and narrows GAP-INTAKE; it starts no J2 work. The proposer is still the deterministic **MOCK**.

Grades: **OBSERVED** (read or ran it), **INFERRED**, **PROPOSED**, **UNVERIFIED**.

## A. Witness correctness

| Review finding | Was (at `395bd444`) | Now | Evidence |
|---|---|---|---|
| Pending proposals in an unbounded `Vec` while the pool holds 63 | **Defect, confirmed.** On the 64th unresolved proposal the pool evicted (FIFO) but the handle stayed: 64 handles for 63 live thoughts. | `World::forget_displaced` drops every handle whose thought the pool no longer holds, at each placement under `Pressure`, and counts it in `thoughts_displaced`. The pool stays the state. | `consecutive_unresolved_proposals_stay_bounded_under_slot_pressure`, for n = 64 and 128: after **every** step `overlay.live() == pending.len() ≤ 63`; at the end exactly the newest 63 seqs remain; `thoughts_displaced == n − 63`; the first handle is refused after its lane is reused; all 63 revisits are `Current`. With the fix removed the test fails at n = 64, seq 63 (63 live, 64 handles). OBSERVED. |
| Failed replay paths lose a handle without discarding | **Defect, confirmed in code.** `ask_candidate` returned on `Ok(Err(_))` after placement, leaving a live thought with no handle; `revisit_pending` did the same on `Ok(Err(_))`. | Both paths now discard the live thought first. `ask_candidate` reports `Proposal::RunRefused(FlowRefusal)` or `Proposal::Displaced`. `place` from main cannot be stale, which is now asserted with `unreachable!`. | Leak invariant: `the_fixture_leaves_nothing_resident` (live = pending = 0; placed = discarded), plus the per-step invariant above. The `RunRefused` branch itself is **not reachable** from the fixture: the admitted Rubicon method never refuses a candidate the store issued, so this path is UNVERIFIED by test. |
| One request per turn, but no time bound | True: `recv()` blocked indefinitely. | `ProposerHandle::with_timeout` (default `DEFAULT_TURN_TIMEOUT` = 5 s). A late answer is `Unavailable::TimedOut`, counted in `timed_out`, and dropped. | `a_late_answer_times_out_and_the_world_keeps_going`: worker stalls 400 ms, turn bound 40 ms, outcome `WorkerUnavailable` before 400 ms; native result kept; nothing placed; the next known observation is native. OBSERVED. |
| Worker termination semantics | Undocumented. | Documented on `ProposerHandle`: the worker blocks on its request channel. `terminate` sends `Stop` and **joins**, so a worker in the middle of a slow answer is joined only after that answer completes (the answer goes nowhere). | INFERRED from code; the timeout test joins a stalled worker at drop. |
| Boundary documented as `dyn Proposer`, code took the concrete mock | True. | A two-method trait `proposer::Proposer { ask, stats }`; `World::resolve` takes `&mut dyn Proposer`. Not a provider framework: no registry, configuration, retry or streaming. | `any_proposer_is_judged_the_same_way`: a local fake that restates another phase is refused as `Mismatch` with no thought placed. OBSERVED. |
| Overstated documentation | Frame invalidation read as dependency invalidation; RSS read as residency. | `witness.md` now says frame-level (coarse) invalidation only, and RSS for a fixture world only. | — |

**Still not claimed:**
- selective (dependency-level) invalidation;
- retained-result reuse (GAP-RETAIN);
- populated-world residency;
- any authorization, attention or cache behaviour;
- real-provider behaviour under timeout.

## B. GAP-INTAKE revisited: structured perception without language

The J0/J1 conclusion was that typed observations would need a classifier. That holds **only for conversational text**. Jarvis already has typed values for its environment and for explicit user actions. home-automation-rs has typed sensor and switch events on a live bus. All findings are OBSERVED unless marked.

### Jarvis (`jarvis-rs/crates/`)

| Source | Typed value | Where | Kind | On the bus today? |
|---|---|---|---|---|
| Pane opened | `Event::PaneOpened(PaneId)` | published only in `app_state/terminal.rs:43-46` (`spawn_pty_for_focused`, **no caller**); live creation in `dispatch.rs:17-33` publishes nothing | environmental | no (dead path) |
| Pane closed | `Event::PaneClosed(PaneId)` | real close is `dispatch.rs:34-40` → `tiling.close_focused()` | environmental | never published |
| Focus changed | `Event::PaneFocused(PaneId)`; `PaneKind` | real change is `status_bar_handlers.rs:78-107`, which sends a JSON string to webviews | environmental (caused by an action) | never published |
| PTY exit | exit code `Option<u32>`; `ServerMessage::PtyExit{pane_id, code}` | `pty_polling.rs:49-66`; `ws_server/protocol.rs:24` | environmental | IPC and mobile only |
| Relay peer connect/disconnect | `RelayEvent::{PeerConnected, PeerDisconnected, …}` | `ws_server/relay_client.rs:15-28` | environmental | mpsc only |
| Tiling window events | `WindowEvent{Created, Destroyed, Moved, Resized, FocusChanged}` | `jarvis-tiling/src/platform/mod.rs:31-37` | environmental | **never constructed** |
| All user commands | `Action` (≈40 variants, `Serialize`) | `actions/action_enum.rs:10-74`; dispatch `dispatch.rs` | explicit action | only `ReloadConfig` → `ConfigReloaded` and `Quit` → `Shutdown` |
| PTY output | raw bytes | `pty_bridge/spawn.rs:157-177` | environmental, content unstructured | IPC and mobile |
| Assistant input, chat text | `String` | `ipc_dispatch.rs:152`; `events.rs:13-20` | **ambiguous conversational** | no |

**Finding:** `EventBus` (`events.rs:27-44`) has **no production subscriber**. The only `.subscribe()` calls are for the separate mobile broadcaster, so the typed environmental events Jarvis defines are mostly never published.

The smallest Jarvis-side step needs no model: publish what the app already knows (pane open, close and focus; PTY exit) at the existing call sites. That is a Jarvis change, PROPOSED and not done here.

### home-automation-rs (`b7146c42`, MIT OR Apache-2.0)

- **Live typed bus:** `SystemEvent` (`crates/core/src/events/mod.rs:13-82`) is published by the MQTT handlers, bridge and automation service, and subscribed by `db_writer`, `state_manager` and `automation`. Its variants:
  - `SensorReading{TempHumidity, Presence{occupied, illumination}, EnergyMeter}`
  - `SwitchState{On, Off}`
  - `DeviceState`, `DeviceDiscovered`, `Automation*`, `DevicePositionUpdated`
- **No door or contact sensor type exists.** "Contact" appears only as presence occupancy, so the example "a door has opened" has no source type today.
- **No OGAR classid is used.**

### Registration authority (read-only, OGAR `cc066698`, lance-graph `6d866c72`)

- **OGAR mints the concept half of a classid** by adding a reviewed row to the `CODEBOOK` in `ogar-vocab/src/lib.rs:1289-1635`.
- **Nothing to reuse:** no row exists for pane, terminal, window, device, sensor or door. No domain block covers desktop, UI, home or IoT; `0x06XX`, `0x10`–`0x16XX` and others are `Unassigned`. The closest rows mean something else: `0x0CXX` is IT automation and `Contact 0x0501` is a CRM contact.
- **Consumer obligations** (preflight Q1–Q5; classid-on-do-call-shape §3):
  - **May:** pull ids via `lance_graph_contract::ogar_codebook::canonical_concept_id` / `render_classid_for_concept`; supply its own `ClassView` (`fields`, `template`, `dolce_category_id`); register `0xF###` behaviour in its **own** `BindStore` under its own domain:appid. erp-rs `0x020C_F000` is the precedent.
  - **Must not:** keep a local codebook, mint ids, decode classids by hand, or use the reserved `0xFFXX` block (DT64's).

**Smallest source-backed registration requirement (posted on EXO-617):**
1. OGAR mints a domain:appid and concepts for the structured observations. For example: pane lifecycle and focus (`pane_id`, `pane_kind`, `focused`), PTY exit (`pane_id`, `code`), and later a home sensor reading (`device_id`, `occupied` / `switch`, time).
2. Jarvis pulls those ids through `contract::ogar_codebook`, supplies a `ClassView` with exactly that field basis, and registers in its own `BindStore` under its prefix, after `OgarAuthority::activate` where that applies.
3. Jarvis publishes the already-typed events at their existing call sites. No classifier and no LLM is involved.

Conversational text stays class (c). It is the only input where a proposer is a candidate for **interpretation**, and even there it would only propose.

## C. Repeatable evidence

`.github/workflows/cogwitness.yml` (new) runs on changes to the witness crate. It uses toolchain 1.100.1 and installs no desktop packages:

- **witness job:** records the resolved lance-graph revision, then runs fmt, clippy `-D warnings` and the tests.
- **disable-controls job:** a matrix of the three features; each matrix entry **passes only if the suite turns red**.

The existing `rust-ci.yml` is unchanged; `cargo fmt --all` there covers only `jarvis-rs` workspace members.

Limit: when #1 was merged the repository showed **no GitHub Actions runs at all**, and this session cannot read Actions settings. Whether this job will run depends on repository permissions (UNVERIFIED).

Commands run in this session (resolved lance-graph `6d866c72`, Linux x86_64):

```bash
cd jarvis-rs/crates/jarvis-cogwitness
cargo +1.100.1 test --no-fail-fast                                          # 14 passed (headless 1, j1_witness 9, j1r_review 4)
cargo +1.100.1 clippy --all-targets --all-features -- -D warnings           # clean
cargo +1.100.1 fmt --check                                                  # clean
cargo +1.100.1 test --test j1_witness --features disable-native-resolution  # red (expected)
cargo +1.100.1 test --test j1_witness --features disable-frame-check        # red (expected)
cargo +1.100.1 test --test j1_witness --features disable-claim-judgement    # red (expected)
```

## D. Project settings

The lance-graph `.claude/settings.json` copied on request is **not committed with this slice**.

Inspection found no credentials, environment secrets or machine paths in it. It does carry:
- hooks that call lance-graph-only scripts;
- board- and spec-specific path grants;
- broad append grants (`tee:*`, `cat >>:*`);
- GitHub MCP write tools that bypass git (`create_or_update_file`, `push_files`);
- an attribution override.

A sanitized proposal would keep the deny rules verbatim, drop all of the above, and add only the pinned-toolchain cargo and rustup commands. It needs a `.gitignore` exception for that one file, because Jarvis ignores `.claude/`. Writing it was blocked by this session's permission guard, so it is left to the repository owner as a separate change.

## E. Coordination

The owner requests on EXO-555, EXO-152, EXO-515 and EXO-146 were re-read at the start of this slice. **There are still no replies.** GAP-RETAIN, GAP-KV, GAP-RUN and GAP-DIRTY were not implemented in Jarvis.
