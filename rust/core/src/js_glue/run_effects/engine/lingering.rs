//! Primitive cancellation receipts. The binding retains callbacks, work and errors.
use super::{Js, JsResult};
use crate::run_engine::settlement::{Activity, drain::Drain};

pub(super) fn outstanding<J: Js>(js: J, kind: &J::Value, started: &J::Value) -> JsResult<J> {
    let activity = Activity::from_effect(&js.text(kind).unwrap_or_default());
    Ok(js.string(activity.on_abort(js.truthy(started))))
}

pub(super) fn drain<J: Js>(js: J, mask: &J::Value) -> JsResult<J> {
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(mask));
    use crate::run_engine::host_plan::codes::{DrainCode, DrainFacts};
    let f = DrainFacts::from_bits(bits);
    Ok(js.number(match Drain::next(f.settled, f.nested, f.abandoned) {
        Drain::Nested(ms) => f64::from(ms),
        Drain::Probe => DrainCode::PROBE,
        Drain::Abandoned => DrainCode::ABANDONED,
        Drain::Receipts => DrainCode::RECEIPTS,
    }))
}
