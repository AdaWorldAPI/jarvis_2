//! The Living Frame's field cards come from DT64's `Resolved::field_view`
//! and OGAR's `render_field_view`; nothing is invented for an unregistered
//! class.
#![cfg(feature = "fieldview")]

use jarvis_cogwitness::fixture::run_replay;

fn card(seq: u32) -> Option<String> {
    run_replay()
        .cards
        .into_iter()
        .find(|(s, _)| *s == seq)
        .map(|(_, h)| h)
}

/// A known observation renders all four registered fields, each at its
/// DT64 mask position, with the admitted method's next phase.
#[test]
fn a_native_observation_renders_every_registered_field_at_its_position() {
    let html = card(1).expect("seq 1 is the known observation");
    for pos in 0..4 {
        assert!(
            html.contains(&format!("data-field-pos=\"{pos}\"")),
            "{html}"
        );
    }
    assert_eq!(html.matches("fieldview-field\"").count(), 4);
    assert!(
        html.contains("Evaluation") && html.contains("Commit"),
        "{html}"
    );
    assert!(
        html.contains("data-class-id=\"0xFFFF\""),
        "concept half via classid_concept"
    );
    assert!(
        !html.contains("data-action-ordinal"),
        "read-only: no actions"
    );
}

/// A refused observation has no next phase: three fields, not four.
#[test]
fn a_refused_observation_renders_no_next_phase() {
    let html = card(6).expect("seq 6 is the stale citation");
    assert_eq!(html.matches("fieldview-field\"").count(), 3);
    assert!(!html.contains("data-field-pos=\"3\""));
}

/// The unknown class has no registered fields: no card at all, and every
/// other observation has one (anti-vacuity).
#[test]
fn an_unregistered_class_renders_nothing() {
    let r = run_replay();
    assert!(
        r.cards.iter().all(|(s, _)| *s != 5),
        "seq 5 is the unknown class"
    );
    assert_eq!(r.cards.len(), 9, "10 observations, one unregistered");
}
