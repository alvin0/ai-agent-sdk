//! Projection and compatibility helpers for the standalone TypeScript utilities.
mod observation;
mod planner;
mod vectors;
use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let input = at("2")?;
    match js.text(&at("1")?).as_deref() {
        Some("captureEvent") => observation::capture(js, args),
        Some("planner") => planner::open(js, input),
        Some("measureItem") => planner::measure(js, &input, at("3")?, at("4")?),
        Some("captureVectors") => vectors::capture(js, &input),
        Some("projectVectors") => vectors::project(js, input, at("3")?, at("4")?),
        _ => Err(js.error("TypeError", "Unknown embedding projection")),
    }
}
