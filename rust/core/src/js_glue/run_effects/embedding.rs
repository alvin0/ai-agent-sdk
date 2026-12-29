//! Projection and compatibility helpers for the standalone TypeScript utilities.
pub(in crate::js_glue) mod observation;
mod planner;
mod vectors;
use super::{Js, JsResult, Type};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let input = at("2")?;
    match js.text(&at("1")?).as_deref() {
        Some("captureEvent") => observation::capture(js, args),
        Some("planner") => planner::open(js, input),
        Some("measureItem") => planner::measure(js, &input, at("3")?, at("4")?),
        Some("captureVectors") => vectors::capture(js, &input),
        Some("projectVectors") => vectors::project(js, input, at("3")?, at("4")?),
        Some("defaults") => defaults(js, args, input),
        _ => Err(js.error("TypeError", "Unknown embedding projection")),
    }
}

fn defaults<J: Js>(js: J, args: &J::Value, input: J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let limits = js.get_static(&input, "batchLimits")?;
    if !matches!(js.type_of(&limits), Type::Undefined | Type::Object) {
        let message = js.string("`batchLimits` must be an object when it is provided");
        return Err(js.throw(js.invoke(&at("4")?, &js.undefined(), &[message])?));
    }
    let fault = at("5")?;
    let identifier = |key| {
        super::super::composition::dispatch(
            js,
            "compositionEmbeddingInput",
            &js.array(&[
                js.string("identifier"),
                js.get_static(&input, key)?,
                fault.clone(),
                js.string(key),
            ])?,
        )
    };
    let provider = identifier("provider")?;
    let model = identifier("model")?;
    let truncation = js.get_static(&input, "truncation")?;
    let concurrency = js.invoke(&at("3")?, &js.undefined(), &[js.get_static(&input, "concurrency")?])?;
    let cache = js.invoke(&at("6")?, &js.undefined(), &[js.get_static(&input, "cache")?])?;
    let identity = super::super::composition::dispatch(
        js,
        "compositionEmbeddingInput",
        &js.array(&[js.string("fallback"), input, fault])?,
    )?;
    js.record_static(&[
        ("provider", provider),
        ("model", model),
        ("cache", cache),
        ("identity", identity),
        (
            "truncation",
            if js.nullish(&truncation) {
                js.string("reject")
            } else {
                truncation
            },
        ),
        (
            "concurrency",
            js.number(js.numeric(&concurrency).unwrap_or(0.).min(f64::from(u32::MAX))),
        ),
    ])
}
