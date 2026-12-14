# JARVIS-0 · J1-S0: standing perception, the parts Jarvis owns

Coordination: EXO-617. This is the first slice of J1-S ("standing perception × attention × projection"): the hardening Jarvis can do on its own. Its goal stays one continuous, reusable perception loop with **zero LLM invocations** on known paths. The proposer is still the deterministic **MOCK**.

## Done in this slice

| Item | Before | Now | Evidence |
|---|---|---|---|
| Redundant focus events | `PaneFocused` was published on every `notify_focus_changed`, even when focus did not change. | Published only when it differs from the focus last published (`perceived_focus`). Every focus path goes through `perceive_pane_focused`. | `an_unchanged_focus_publishes_nothing`: re-focusing the focused pane, and cycling focus with one pane, publish nothing. The earlier sequence tests still pass. |
| Outstanding proposer work | Only the caller's wait was bounded (`with_timeout`); a timed-out turn kept the worker busy, and the next turn queued behind it. | `with_max_outstanding` (default 1). A turn beyond the bound is refused as `Unavailable::Saturated` at once, not queued. A restarted worker starts with a fresh count. | `work_left_by_a_timeout_saturates_the_worker_instead_of_queueing`: the first turn times out and stays outstanding; the second is refused at once; a known observation is still native; once the stalled turn finishes, turns are accepted again. Passed 3 consecutive runs after fixing a race in my own counter (decrement before reply). |
| Disable-control CI false positives | A matrix entry passed whenever `cargo test` exited non-zero, so a compile error, dependency failure or crash counted as "the control was caught". | A separate step must **build** the witness with the control; the run then passes only if the test log shows `test result: FAILED` with ≥ 1 failed test. | `.github/workflows/cogwitness.yml`; the local CI script mirrors it. |

## Requested from owners (not built in Jarvis)

| Need | Owner | What Jarvis needs |
|---|---|---|
| Perception vocabulary | OGAR (`ogar-vocab` CODEBOOK) | Concepts and a domain for pane lifecycle and focus, PTY exit, and sensor reading. Today there is no event or activity family, and the candidate blocks are `Unassigned`. |
| `SubscriptionTable × WideFieldMask × DR` | lance-graph contract (`standing_mask`), DT64 / DR | A field basis registered for those classes, so a panel subscribes with an interest mask over registered field positions. Without it the mask would rest on a local field order, which would be a shadow registry. |
| Incremental projection with pre-frame authorization | A2UI (EXO-515) | A `NodeDelta` path without a session, with values wider than u8, and `project_surface` RBAC before framing. |
| EventBus subscriber lifecycle and missed-event recovery | Jarvis, once a subscriber exists | `tokio::broadcast` reports `Lagged(n)` to a slow subscriber. The recovery contract (re-read state, or re-seal and refuse stale) should follow the substrate's frame currency, not a local replay log. To be designed together with the subscriber, after the vocabulary exists. |
