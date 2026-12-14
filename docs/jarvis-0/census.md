# JARVIS-0 · Baseline, census and native mapping

Coordination: EXO-617 (Linear, lance-graph · Agent2Agent Board). Evidence grades: **OBSERVED** (read the source or ran it), **INFERRED** (worked out but not run), **PROPOSED**, **UNVERIFIED** (claimed by someone else, owner confirmation outstanding).

## 1. Upstream baseline (OBSERVED)

| Item | Value |
|---|---|
| Fork | `AdaWorldAPI/jarvis` `main` @ `0717d7eb9bdd72dab082d195f910a9cd144ea968` (upstream `dyoburon/jarvis`, MIT) |
| Platform | Linux x86_64 cloud container, 4 vCPU, 15 GiB RAM, no display |
| Toolchain (Jarvis) | `cargo 1.97.0` / `rustc 1.97.0` (container stable) |
| System packages | the CI list from `.github/workflows/rust-ci.yml`: `libx11-dev libxcb1-dev libxkbcommon-dev libwayland-dev libgtk-3-dev libxkbcommon-x11-dev libsoup-3.0-dev libwebkit2gtk-4.1-dev libxdo-dev` |
| Build | `cd jarvis-rs && cargo build --workspace --locked`: **ok**, 2 m 19 s cold |
| Test | `cd jarvis-rs && cargo test --workspace --locked --no-fail-fast`: **637 passed, 0 failed, 0 ignored** |
| Lockfile | `jarvis-rs/Cargo.lock` is committed and was used with `--locked` |

Without the system packages, the build stops at `gdk-sys` (`gdk-3.0` not found). This is an environment limit, not a source defect.

Tests per crate (inline `#[cfg(test)]`; there is no `tests/` directory):

| Crate | Passed |
|---|---|
| jarvis-config | 158 (+1 doctest) |
| jarvis-app (`jarvis` bin) | 106 |
| jarvis-tiling | 87 |
| jarvis-renderer | 83 |
| jarvis-platform | 76 |
| jarvis-webview | 73 |
| jarvis-common | 47 |
| jarvis-ai | 5 (all in the tool sandbox; none for the router, session or clients) |
| jarvis-relay | 1 |
| jarvis-social | 0 |

Not run: clippy `-D warnings`, `cargo audit`, and the macOS and Windows matrix. The app was not launched, because the container has no display.

## 2. Jarvis architecture census (OBSERVED unless marked)

Paths are under `jarvis-rs/crates/`.

### Event and action vocabulary
- `jarvis-common/src/actions/action_enum.rs:10`, `Action`. The assistant-related variants are `OpenAssistant`, `PushToTalk` and `ReleasePushToTalk`. Plugins open through `OpenURL("jarvis://localhost/plugins/{id}/{entry}")`.
- `jarvis-common/src/events.rs`: `Event` and `EventBus` (a tokio broadcast channel). Only `ConfigReloaded` and `Shutdown` are ever published, and **nothing subscribes**.
- `PushToTalk` falls into `dispatch.rs`'s catch-all. Whisper (`jarvis-ai/src/whisper.rs`) is an HTTP client that nothing calls.

### Lifecycle and dispatch
`main.rs` sets up `EventLoop`, `JarvisApp` and `run_app`. `event_handler.rs` handles `about_to_wait`, which calls `poll_and_schedule` (`polling.rs:12`). That polls presence, assistant, webview, PTY, chat, mobile, relay and menu in turn.

### Where the model is invoked and context assembled
1. User text arrives on one of two routes. The native overlay route is `assistant.rs:27-35`, which calls `assistant_tx.send`. The WebView route is IPC `"assistant_input"`, which goes through `ipc_dispatch.rs` to `handle_assistant_input` (`assistant_handlers.rs:43`).
2. `ensure_assistant_runtime` (`assistant.rs:63`) spawns `assistant_task` on a single-worker tokio runtime.
3. `jarvis-app/src/app_state/assistant_task.rs:6-45` hard-codes `ClaudeConfig::from_env()` and a system prompt. It then loops `user_rx.recv()` → `session.chat_streaming(&client, &msg, on_chunk)`.
4. Context is assembled in `jarvis-ai/src/session/chat.rs:69-85`. It pushes the user message, calls `build_messages()` (system prompt + history), then calls `send_message_streaming`. **No terminal, pane, file or world context is injected.**
5. `SkillRouter` (`router.rs:64`, `:84`) and `GeminiClient` are **not used by the app**. The live path is Claude-only.
6. Tool calls: the assistant session configures no tools, and `chat_streaming` ignores `tool_calls`. The built-in `run_command`, `write_file` and other tools, and `ToolSandbox`, have no caller outside jarvis-ai. **Today the assistant has no shell or file authority.** WebViews do have IPC authority (`pty_input`, `read_file` for images ≤ 5 MB, clipboard, `open_url`).

**Insertion seam for "decide before a prompt is built"** (PROPOSED, not wired in this PR): the top of `Session::chat_streaming`, between the user-message push (`chat.rs:77`) and `build_messages()` (`:81`). The equivalent app-side seam is between `recv()` and `chat_streaming` in `assistant_task.rs:33-39`. See §5, GAP-INTAKE, for why J0/J1 does not wire it.

### WebView and plugins
- wry setup is in `jarvis-webview/src/manager/lifecycle.rs`, using the custom `jarvis://` protocol. The navigation allowlist is `handlers.rs:29`.
- IPC: `IpcMessage{kind, payload}` (`ipc.rs:13`) arrives from JS. Rust replies with `window.jarvis.ipc._dispatch(kind, payload)` (`ipc.rs:432`, `handle.rs:50`). An allowlist sits at `ipc_dispatch.rs:15`.
- Local plugins live at `~/.config/jarvis/plugins/*/plugin.toml` (`jarvis-config/src/toml_loader/plugins.rs`). They are served with a MIME type taken from the file extension (`content.rs`) and opened from the palette.
- There is no generic state or subscribe IPC kind. A push channel would need a new allowlisted kind (manual `docs/manual/08-plugins.md` §8.6–8.7).

### Other crates
- `jarvis-tiling` is pure: it depends on `jarvis-common`, serde and thiserror only.
- `jarvis-renderer` uses wgpu 24, winit 0.30 and glyphon.
- `jarvis-platform`'s `notify` uses `osascript` on macOS and only logs elsewhere; the app never calls it.
- `jarvis-relay` is a standalone WebSocket relay that pairs desktop and mobile and forwards opaque E2E frames. It was read for reference only.

## 3. Existing native capability mapping

Revisions read: lance-graph `6d866c728675b6ee89280f05b23c0dbc8ebb643f`, ndarray `9d4595734d19f6d41ade501b31a4bd3cc4600afa`, OGAR `cc066698d8c7a44ecbe78f86172a3d928ff67cf7`, a2ui-rs `944570a2bb936ed6fe1f3a0650056ac1120b1fc9`.

| Capability | Owner seam | Where | Grade | Used by J0/J1 |
|---|---|---|---|---|
| Typed proposal boundary: parse once, store-issued `MethodRef`, admit, run the contract's transition, judge the claim, never obey it | `lance-graph-flow` (LG-COG-001 P2) | `crates/lance-graph-flow/src/lib.rs` `parse_candidate`, `validate_microcode`, `resolve`, `run`, `judge` | OBSERVED; owner tests 22/22 pass at `6d866c72` | **yes** |
| Alternatives as resident thoughts W1..=63: generation-checked, replay = full recompute, no landing | `lance-graph-flow::overlay` over `lance-graph-thought-git::slots::SlotPool` | `overlay.rs`, `slots.rs` | OBSERVED | **yes** |
| Method registry and admission | `lance-graph-dt64::BindStore` (`register`, `resolve`, `Resolved::methods_on`, `method_ref`, `admit`) | `dt64/src/lib.rs:1134,1202,1265` | OBSERVED | **yes** |
| Reference currency: frames compared by issue identity | `lance-graph-dt64::dr::FrameStore` / `Frame` (`seal`, `advance`, `check`, `FrameRefusal`) | `dt64/src/dr.rs:382-515` | OBSERVED | **yes** |
| Registered behaviour used in the fixture | the Rubicon lifecycle, `0xFFFF_F601` / method 0, registered by DT64 from its compiled table | `dt64/src/rubicon.rs` | OBSERVED | **yes** |
| Hypothetical row writes in W1..63 over W0, `RowDelta`, `resolve::decide` | `lance-graph-thought-git::spaces` | `spaces.rs:342-721`, `resolve.rs:67` | OBSERVED; not used, since J0/J1 has no row world | no |
| Cast intent feed (EXO-583) | `lance-graph-planner::BatchWriter::cast` | `batch_writer.rs:132` | OBSERVED, no production caller; pulls the planner (sibling `../../../ndarray` path dependency) | no, see GAP-DIRTY |
| Dirty ∩ interest | `contract::standing_mask::{fires, SubscriptionTable}` | `contract/src/standing_mask.rs:70-140` | OBSERVED, not connected to BatchWriter | no |
| Cube views, terminals, admitted view fold | `lance-graph-xlog` | `cube.rs` | OBSERVED by the EXO-547 owner (#2324–#2328) | no (J2) |
| A2UI down-wire delta | `ogar-a2ui-frame::{NodeDelta, Frame}`; `a2ui-server::project_surface` RBAC before framing; `a2ui-paint::spatial`; wasm `FieldviewClientWasm` | OGAR `crates/ogar-a2ui-frame/src/lib.rs:124-284`; a2ui-rs `project.rs:70`, `render_stream.rs:124` | OBSERVED | no, see GAP-A2UI |
| Governed effects | `contract::action::commit_via`; OGAR `ActionInvocation`, `NativeCommandExecutor` | `contract/src/action.rs:371` | OBSERVED (names only) | no (J4) |

### The three kinds of delta

**A. Perceptual delta.** There is no producer of observations in Jarvis today. In the owner seam, *touched* is a cast (EXO-583, and it has no production caller), *changed* would be a WHEN guard (EXO-578, open), *admitted* is `BindStore::admit`, and *sealed* is a `FrameStore` seal. *Durable* is a commit through the canonical writer, which J0/J1 never reaches. J0/J1 models the sensor's reading as a store-issued `Frame` cited by the observation. A dependency change is `FrameStore::advance`, which refuses every older frame. No dirty plane is introduced.

**B. Cognitive delta.** A known observation is a registered class with exactly one method ON the changed field. It runs natively through `lance_graph_flow::run`. A contradiction (an external assertion disagrees with the admitted result) or an unknown class recruits one bounded proposal turn. That proposal is a Candidate Observation in a thought-git lane, judged by the admitted method. It is never truth, never authorization and never a durable commit. No second cognitive engine exists here; the only "logic" this crate adds is the order of owner calls.

**C. Numerical delta.** **Exact K/V continuation is not exposed anywhere** (OBSERVED). The ndarray OpenChat `KvCache` is private (`src/hpc/openchat/inference.rs:35`). `generate()` always calls `reset()`, positions are implicit (an internal `seq_len`), and there is no model, weights, prefix or generation identity. GPT-2 (`src/hpc/gpt2/inference.rs`) and lance-graph `reader-lm` follow the same pattern. `RopeCache::apply_qk_f32` takes explicit positions but has no engine caller. `lance-graph-onnx` has no Attention, RoPE or KV operator, and D-NAM is documentation plus a validator only. DR64/DR256 `RouteVersion` is the only generation identity, and it is not linked to any transformer cache. Graph-semantic attention (planner `AutocompleteCache`, `AttentionEdge`) is **not** numerically equivalent to K/V reuse. Retained-derivation reuse is a third, separate thing. No KV engine is built in Jarvis (GAP-KV).

## 4. Reference harvest: ADK-Rust and VTCode

Revisions: `AdaWorldAPI/adk-rust` @ `4aa2c8e4d04875e331f9b3c85e0bf50c8f5bc1af` (Apache-2.0); `AdaWorldAPI/VTCode` @ `6eede18fa29aaa9cd9fdd69e03c852bf83b144f1` (MIT OR Apache-2.0; `THIRD-PARTY-NOTICES` names Apache-2.0 code ported from OpenAI Codex). **Nothing was copied and no dependency was added.** Classification is relative to a consumer whose world state lives in the cognitive substrate.

| Capability | Source (file:line, symbol) | Class |
|---|---|---|
| PCM frame | adk-audio `src/frame.rs:21` `AudioFrame` | ADAPTER CANDIDATE |
| STT / TTS / VAD contracts | adk-audio `traits/stt.rs:70` `SttProvider`; `traits/tts.rs:82` `TtsProvider`; `traits/vad.rs:18` `VadProcessor` | ADAPTER CANDIDATE |
| Turn-taking edges | adk-audio `desktop/turn.rs:114,150` `VoiceActivityEvent`, `VadTurnManager` | ADAPTER CANDIDATE |
| Mic/speaker I/O | adk-audio `desktop/capture.rs:40`, `playback.rs:60` (cpal, feature-gated) | REFERENCE ONLY |
| Pipeline control | adk-audio `pipeline/types.rs:17` `PipelineControl{Stop,Pause,Resume}` | MISSING: no Interrupt in adk-audio |
| Voice agent builder | adk-audio `pipeline/builder.rs:27` | CONTRADICTION: the agent sits inside the audio runtime |
| Bidirectional session with `interrupt()`, `clear_audio()` | adk-realtime `src/session.rs:49-94` `RealtimeSession` | ADAPTER CANDIDATE (best barge-in reference) |
| Host-decided barge-in | adk-realtime `config.rs:22` `InterruptionDetection::Manual` | ADAPTER CANDIDATE |
| Mid-session context swap | adk-realtime `session.rs:12,103` `mutate_context` | ADAPTER CANDIDATE |
| Runner that executes tools itself | adk-realtime `runner.rs:105,305` `RealtimeRunner` | CONTRADICTION |
| Provider factory | adk-realtime `model.rs:37` (tungstenite, livekit, str0m, cmake) | REFERENCE ONLY |
| Streaming model contract | adk-core `model.rs:8` `Llm::generate_content` | ADAPTER CANDIDATE (bounded-proposer shape) |
| Model capability descriptor | adk-model `openrouter/discovery.rs:26,60` `OpenRouterModel` (modalities, context length) | ADAPTER CANDIDATE; no first-class descriptor |
| Retry; tool-call parse from text | adk-model `retry.rs:5`; `tool_call_parser.rs:41` | ADAPTER CANDIDATE |
| Golden-trajectory eval schema and scorers | adk-eval `schema.rs:44-197`, `scoring.rs:12-151` | ADAPTER CANDIDATE |
| Evaluator, LLM judge | adk-eval `evaluator.rs:54`, `llm_judge.rs:12` (bound to adk-runner) | REFERENCE ONLY |
| Browser sensing | adk-browser `session.rs:29`, `toolset.rs:62` (thirtyfour + external WebDriver) | REFERENCE ONLY |
| Headless and interactive event stream | VTCode `crates/common/vtcode-exec-events/src/lib.rs:85,127` `EventEmitter`, `ThreadEvent` | ADAPTER CANDIDATE (serde-only) |
| Trajectory interchange | VTCode `vtcode-exec-events/src/atif/mod.rs:45,316` (ATIF v1.4) | ADAPTER CANDIDATE (comparator format) |
| On-demand capability discovery | VTCode `vtcode-core/src/tools/registry/tool_search_index.rs:22` `ToolSearchEngine` | ADAPTER CANDIDATE; `SessionToolCatalog` REFERENCE ONLY |
| Context compaction | VTCode `vtcode-core/src/compaction/*` | REFERENCE ONLY |
| Agent-owned memory | VTCode `compaction/memory_envelope/mod.rs:71` | CONTRADICTION |
| Snapshots and resume | VTCode `core/agent/snapshots/mod.rs:37`, `program_resume.rs:24` | CONTRADICTION as written (the runtime owns the conversation state) |
| Differential eval harness | VTCode `crates/codegen/vtcode-eval/src/{executor,metric}.rs` (`run_suite`, `pass_at_k`) | ADAPTER CANDIDATE (best comparator base) |

No harvested capability is an EXISTING NATIVE EQUIVALENT of a lance-graph seam. The closest are VTCode's event stream and ATIF trajectory: they occupy the same niche as the witness report, but under agent-owned state. LanceCraft (EXO-454) was not written to; this census stays in Jarvis.
