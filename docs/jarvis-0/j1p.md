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

## Still open
- **The class-registration gap:** OGAR has no concepts for pane, terminal, device or sensor, so there is no `ClassView`/`BindStore` registration and no intake into the witness yet.
- **Live updates:** these need a subscriber on the bus plus a push IPC kind into the plugin, or the A2UI `NodeDelta` surface (GAP-A2UI).
- **Owner replies:** still none on EXO-555 / 152 / 515 / 146.
