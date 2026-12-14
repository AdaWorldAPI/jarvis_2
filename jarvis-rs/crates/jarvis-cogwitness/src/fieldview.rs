//! The Living Frame's field cards, from owner pieces only (EXO-617 synergy):
//!
//! ```text
//! BindStore::resolve(view, class) ─▶ Resolved::field_view(&WideFieldMask::full_for(n))
//!   ─▶ FieldRow{position, label, predicate}  (DT64: the fieldview without the value)
//!   ─▶ FieldView{.., value}                  (this module: the value text per position)
//!   ─▶ ogar_render_askama::render_field_view  (OGAR: escaped, position-addressed HTML)
//! ```
//!
//! The only glue here is the value text per field position. Positions come
//! from DT64's Rubicon constants, never from a hand-written order. The class's
//! concept half comes from `ogar_codebook::classid_concept`, never from
//! decoding the classid by hand. The card is read-only: no actions are
//! emitted.

use lance_graph_contract::class_view::WideFieldMask;
use lance_graph_contract::ogar_codebook::classid_concept;
use lance_graph_dt64::rubicon::{COUNTERFACTUAL, EFFECT, NEXT_PHASE, PHASE, RUBICON_REV};
use ogar_render_askama::{render_field_view, FieldView};

use crate::{Outcome, Step, World};

/// The value text of `pos` for this step, or `None` when the step did not
/// produce it (a refused observation has no next phase).
fn value(step: &Step, pos: u8) -> Option<String> {
    let next = match &step.outcome {
        Outcome::Native { next } | Outcome::Contradiction { native: next, .. } => Some(*next),
        _ => None,
    };
    Some(match pos {
        PHASE => format!("{:?}", step.phase),
        EFFECT => format!("{:?}", step.verdict.effect),
        COUNTERFACTUAL => format!("{:?}", step.verdict.counterfactual),
        NEXT_PHASE => match next? {
            Some(c) => format!("{c:?}"),
            None => "Hold".to_string(),
        },
        _ => return None,
    })
}

/// One field card for `step`, or `None` if its class has no registered
/// fields in `world` (an unknown class renders nothing; nothing is invented).
#[must_use]
pub fn card(world: &World, step: &Step) -> Option<String> {
    let resolved = world
        .store
        .resolve(&world.view, step.class, RUBICON_REV)
        .ok()?;
    let mask = WideFieldMask::full_for(resolved.schema.field_count);
    let fields: Vec<FieldView> = resolved
        .field_view(&mask)
        .filter_map(|row| {
            value(step, row.position).map(|value| FieldView {
                position: row.position,
                label: row.label.to_string(),
                predicate: row.predicate.to_string(),
                value,
            })
        })
        .collect();
    let title = format!("#{} {} · {}", step.seq, step.label, step.outcome.tag());
    render_field_view(
        classid_concept(step.class),
        "rubicon lifecycle (DT64 hard-coded behaviour)",
        &format!("{:08x}", step.seq),
        &title,
        &fields,
        &[],
    )
    .ok()
}
