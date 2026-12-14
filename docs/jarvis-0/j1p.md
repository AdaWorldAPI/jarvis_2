# JARVIS-0 · J1-P: structured perception on the bus, cockpit Living Frame

Coordination: EXO-617. This slice follows #2 (J1-R) and #4 (fmt). It is the part of J1-P that needs no owner action: Jarvis now publishes the typed pane events it already defines. Registering those events as cognitive observation classes still needs OGAR concepts; see `j1r.md` §B.

## 1. Pane lifecycle and focus on the existing `EventBus` (OBSERVED)

Before this slice, `Event::PaneOpened`, `PaneClosed` and `PaneFocused` existed in `jarvis-common` but were never published from a live path: the only `PaneOpened` publish was in dead code. Now each is published where the tiling tree actually changes. No classifier, model or new vocabulary is involved.

| Event | Published at | Only when |
|---|---|---|
| `PaneOpened(PaneId)` | `dispatch.rs`: `NewPane`, `SplitHorizontal`, `SplitVertical` | the tiling split succeeded (`split` / `execute` returned `true`) |
| `PaneClosed(PaneId)` | `dispatch.rs` `ClosePane`; `lifecycle.rs` `handle_panel_close` | the tiling close succeeded |
| `PaneFocused(PaneId)` | `status_bar_handlers.rs` `notify_focus_changed` (every focus path goes through it) | always, with the focused id |

- **Helpers:** `jarvis-app/src/app_state/perception.rs`.
- **Tests:** the same file, run on a headless `JarvisApp` that subscribes to the real bus.
  - A split publishes `PaneOpened(new)`; a close publishes `PaneClosed(same)`.
  - A focus change publishes `PaneFocused(focused)`.
  - **Can stay silent:** a refused close of the last pane publishes nothing, and so does a `NewPane` refused at the panel limit.
- **What this changes:** only the publications. Webview creation and teardown are as before. The bus still has no production subscriber; who consumes these events is the next decision.

Checks: `cargo test --workspace --locked` gives **641 passed / 0 failed** (637 + 4). `cargo fmt --all -- --check` is clean. Workspace clippy `-D warnings` reports errors only in files this slice does not touch (`music_library.rs`, `music_handlers.rs`, `emulator_handlers.rs`, `core.rs`, `boot/sequence.rs`, `jarvis-relay`), so they predate it.

## 2. Living Frame in the report-rs cockpit shell

- **What changed:** the read-only panel now uses the report-rs cockpit layout — the `a2-shell` page frame (topbar, side panel, main pane), KPI tiles, cards and `st-*` status chips — and the a2ui dark theme. It is still rendered from the same `report.js` of an actual replay.
- **Provenance:** `plugin/living-frame/portal.css` is a static copy, with the source in its header:
  - report-rs @ `a69f24a8`: `templates/portal_style.html` plus the `cockpit.css`, `shell.css` and `motion.css` it includes, Apache-2.0;
  - a2ui-rs @ `944570a2`: `a2ui-theme/assets/themes.css`, MIT.

  The askama tags were resolved statically. CSS only: no askama, htmx, IPC or behaviour was copied.
- **KPI tiles** count the report's own rows: resolved natively, recruited the model, refused before running, durable writes.
- **Checked:** rendered in headless Chromium, 15 rows. Not opened inside a running Jarvis (no display).

## 3. Synergy map: a2ui-rs, askama ClassView, WideFieldMask (the ERB fieldview pattern), OGAR, ndarray

Read-only census at a2ui-rs `944570a2`, OGAR `cc066698`, ndarray `9d459573` and lance-graph `6d866c72`. Every row was read at source.

**Pipeline as it exists:**

```
ClassView → BindStore::resolve → WideFieldMask (∩ role)
  → Resolved::field_view → FieldRow{position, label, predicate}
  → [value text]
  → FieldView → OGAR askama render_field_view → HTML
```

`NodeDelta` is the incremental sibling of the HTML render. Every stage exists except the value glue and the transport into Jarvis.

| Capability | Where | Used here |
|---|---|---|
| Field rows for a mask (the ERB fieldview pattern) | lance-graph-dt64 `Resolved::field_view` / `FieldRow` (`lib.rs:721,744`) | **yes** |
| Field mask (bit n = field n) | contract `class_view::WideFieldMask` (`full_for`, `intersect`, `from_positions`) | **yes** |
| Escaped, position-addressed HTML of a node | OGAR `ogar-render-askama::render_field_view` / `FieldView` (`field_view.rs:58,109`) | **yes**, behind the `fieldview` feature |
| Concept half of a classid without hand decoding | contract `ogar_codebook::classid_concept` | **yes** |
| RBAC projection (surface ∩ role, fail-closed) | a2ui-server `project::project_surface` (`project.rs:70`) | not yet: there is one role and no role mask |
| Incremental repaint (`NodeDelta` → HTML), native | a2ui-wasm `FieldviewClient::apply_node_delta` (wasm is a feature) | not yet: values are one u8 per field and 12 bytes at most, too narrow for `PaneId` and sensor values |
| Field-level subscription (dirty ∩ interest) | contract `standing_mask::SubscriptionTable` (`standing_mask.rs:70-143`) | not yet: it needs a classid'd field basis for pane events (OGAR) |
| Folds over perception streams | ndarray `masked_code_counts_u8`, `PowerSums`, `CrossPowerSums` (`simd_masking_ops.rs`) | not yet: ndarray is already in the lockfile through thought-git |
| Class → `ClassView` adapter | OGAR `ogar-class-view::OgarClassView` | once OGAR mints perception concepts |
| Event or activity class family | **none in OGAR**; closest are `project_journal`, `automation_trigger`, `vital_sign` | — |

**Implemented in this PR** (feature `fieldview`, boundary only):
- `src/fieldview.rs` renders each observation of a registered class as an OGAR field card. The only glue is the value text per DT64 Rubicon position (`PHASE`, `EFFECT`, `COUNTERFACTUAL`, `NEXT_PHASE`).
- An unregistered class renders nothing.
- The card is read-only: no actions are emitted.
- Tests in `tests/fieldview.rs`:
  - all four fields appear at their positions, and the concept half is `0xFFFF` from the codebook API;
  - a refused observation has no next phase;
  - the unknown class has no card, with 9 of 10 observations carded (anti-vacuity).
- The panel shows the cards above the table.

**Dependency facts** (OBSERVED in the lockfile):
- There is one `lance-graph-contract` source; OGAR and the witness unify on lance-graph `main`.
- `ogar-render-askama` brings `askama_axum`, `axum-core` and `http` types, because of a feature-unification constraint documented in OGAR's `Cargo.toml`. It brings no tokio, hyper or reqwest.
- These appear only with the `fieldview` feature. The headless core (default features) is unchanged.

**Contradictions and risks:**
- ClassId is u16 in `class_view` but u32 in rbac and DT64; pass `classid_concept()`, never `>> 16`.
- `project_surface` refuses an empty role, so a "show all" view needs an explicit full mask.
- `DesktopSession` and `project_node` need an Argon2id-keyed session, so they are not used locally.

**Needs owners:**
- **OGAR:** perception concepts; optionally make `askama_axum` an optional dependency of `ogar-render-askama`.
- **A2UI:** a `NodeDelta` with wider values and no session, and a JS or wry-side applier.
- **lance-graph:** optionally a `FieldRow → FieldView` bridge.

## Still open
- **The class-registration gap:** OGAR has no concepts for pane, terminal, device or sensor, so there is no `ClassView`/`BindStore` registration and no intake into the witness yet.
- **Live updates:** these need a subscriber on the bus plus a push IPC kind into the plugin, or the A2UI `NodeDelta` surface (GAP-A2UI).
- **Owner replies:** still none on EXO-555 / 152 / 515 / 146.
