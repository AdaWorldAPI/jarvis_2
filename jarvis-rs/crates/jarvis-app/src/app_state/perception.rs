//! J1-P structured perception: publish the pane lifecycle Jarvis already
//! knows, as the typed `Event`s `jarvis-common` already defines, on the
//! existing `EventBus`.
//!
//! No classifier, no model and no new vocabulary: each event is the typed
//! value at the point where the tiling tree changes. What consumes these
//! events (a cognitive intake, the Living Frame) is a separate decision.
//! Registering them as cognitive observation classes needs OGAR concepts
//! that do not exist yet (EXO-617, `docs/jarvis-0/j1r.md` §B).

use jarvis_common::events::Event;
use jarvis_common::types::PaneId;

use super::core::JarvisApp;

impl JarvisApp {
    /// A pane entered the tiling tree.
    pub(super) fn perceive_pane_opened(&self, pane_id: u32) {
        self.event_bus.publish(Event::PaneOpened(PaneId(pane_id)));
    }

    /// A pane left the tiling tree.
    pub(super) fn perceive_pane_closed(&self, pane_id: u32) {
        self.event_bus.publish(Event::PaneClosed(PaneId(pane_id)));
    }

    /// Focus moved to a pane. Published only when it differs from the focus
    /// last published: re-focusing the focused pane (or a focus command that
    /// cannot move, e.g. with one pane) is not a perception.
    pub(super) fn perceive_pane_focused(&self, pane_id: u32) {
        if self.perceived_focus.replace(Some(pane_id)) != Some(pane_id) {
            self.event_bus.publish(Event::PaneFocused(PaneId(pane_id)));
        }
    }

    /// After a tiling mutation that may move focus (a close): publish the
    /// newly focused pane if focus is no longer on `before`.
    pub(super) fn perceive_focus_if_moved(&self, before: u32) {
        let now = self.tiling.focused_id();
        if now != before {
            self.perceive_pane_focused(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app_state::core::JarvisApp;
    use jarvis_common::actions::Action;
    use jarvis_common::events::Event;
    use jarvis_common::types::PaneId;
    use jarvis_config::schema::JarvisConfig;
    use jarvis_platform::input::KeybindRegistry;
    use tokio::sync::broadcast::error::TryRecvError;

    fn app() -> JarvisApp {
        let config = JarvisConfig::default();
        let registry = KeybindRegistry::from_config(&config.keybinds);
        JarvisApp::new(config, registry)
    }

    fn drain(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            match rx.try_recv() {
                Ok(e) => out.push(format!("{e:?}")),
                Err(TryRecvError::Empty | TryRecvError::Closed) => return out,
                Err(TryRecvError::Lagged(_)) => continue,
            }
        }
    }

    /// A split opens the new pane and moves focus to it; closing it removes
    /// it and moves focus to a remaining pane: a subscriber never holds the
    /// focus on a closed pane.
    #[test]
    fn a_split_and_a_close_publish_the_pane_and_where_focus_went() {
        let mut app = app();
        let first = app.tiling.focused_id();
        let mut rx = app.event_bus.subscribe();
        app.dispatch(Action::SplitHorizontal);
        let opened = app.tiling.focused_id();
        assert_ne!(opened, first);
        assert_eq!(
            drain(&mut rx),
            vec![
                format!("{:?}", Event::PaneOpened(PaneId(opened))),
                format!("{:?}", Event::PaneFocused(PaneId(opened))),
            ]
        );

        app.dispatch(Action::ClosePane);
        let now = app.tiling.focused_id();
        assert_ne!(now, opened, "focus left the closed pane");
        assert_eq!(
            drain(&mut rx),
            vec![
                format!("{:?}", Event::PaneClosed(PaneId(opened))),
                format!("{:?}", Event::PaneFocused(PaneId(now))),
            ]
        );
    }

    /// Focus that does not change is not re-published: re-focusing the
    /// focused pane, or cycling focus with a single pane.
    #[test]
    fn an_unchanged_focus_publishes_nothing() {
        let mut app = app();
        app.dispatch(Action::SplitVertical);
        let focused = app.tiling.focused_id();
        let mut rx = app.event_bus.subscribe();
        app.dispatch(Action::FocusPane(focused));
        assert!(drain(&mut rx).is_empty(), "same pane again");

        let mut single = self::app();
        let mut rx = single.event_bus.subscribe();
        single.dispatch(Action::FocusNextPane);
        let first = drain(&mut rx);
        assert!(first.len() <= 1, "at most the initial focus: {first:?}");
        single.dispatch(Action::FocusNextPane);
        single.dispatch(Action::FocusPrevPane);
        assert!(drain(&mut rx).is_empty(), "one pane: focus cannot move");
    }

    /// Closing a pane that is not focused leaves focus where it was: no
    /// focus event.
    #[test]
    fn closing_an_unfocused_pane_publishes_no_focus_event() {
        let mut app = app();
        let first = app.tiling.focused_id();
        app.dispatch(Action::SplitVertical);
        let second = app.tiling.focused_id();
        let mut rx = app.event_bus.subscribe();
        app.handle_panel_close(first);
        assert_eq!(app.tiling.focused_id(), second);
        assert_eq!(
            drain(&mut rx),
            vec![format!("{:?}", Event::PaneClosed(PaneId(first)))]
        );
    }

    #[test]
    fn a_focus_change_publishes_the_focused_pane() {
        let mut app = app();
        app.dispatch(Action::SplitVertical);
        let mut rx = app.event_bus.subscribe();
        app.dispatch(Action::FocusPrevPane);
        let focused = app.tiling.focused_id();
        assert_eq!(
            drain(&mut rx),
            vec![format!("{:?}", Event::PaneFocused(PaneId(focused)))]
        );
    }

    /// Can stay silent: closing the last pane is refused by the tiling tree,
    /// so nothing is published.
    #[test]
    fn a_refused_close_publishes_nothing() {
        let mut app = app();
        let mut rx = app.event_bus.subscribe();
        app.dispatch(Action::ClosePane);
        assert!(drain(&mut rx).is_empty());
    }

    /// A split refused at the panel limit publishes nothing.
    #[test]
    fn a_refused_new_pane_publishes_nothing() {
        let mut app = app();
        let max = app.config.layout.max_panels as usize;
        while app.tiling.pane_count() < max {
            app.dispatch(Action::NewPane);
        }
        let mut rx = app.event_bus.subscribe();
        app.dispatch(Action::NewPane);
        assert!(drain(&mut rx).is_empty());
    }
}
