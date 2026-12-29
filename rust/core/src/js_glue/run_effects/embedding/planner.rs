//! Pull-based planner. A boundary suspends before the lookahead item is
//! appended. The host generator owns iterator close and the yield itself.
use super::{Js, JsResult};
use crate::js_glue::callback::bind_callback;

fn text<J: Js>(j: J, parts: &J::Value) -> JsResult<J> {
    let read = j.entry("embeddingPartText", |j, [p, ..]| j.get_static(&p, "text"))?;
    j.call_static(&j.call_static(parts, "map", &[read])?, "join", &[j.string("")])
}

pub(super) fn measure<J: Js>(j: J, host: &J::Value, item: J::Value, estimate: J::Value) -> JsResult<J> {
    let text = text(j, &j.get_static(&item, "contentParts")?)?;
    let default = j.equal(&estimate, &j.get_static(host, "defaultEstimate")?);
    let mut tokens = if default {
        j.undefined()
    } else {
        j.invoke(&estimate, &j.undefined(), std::slice::from_ref(&text))?
    };
    let encoded = j.call_static(&j.get_static(host, "encoder")?, "encode", &[text])?;
    let bytes = j.get_static(&encoded, "byteLength")?;
    if default {
        tokens = j.invoke(
            &j.get_static(host, "estimateTokensFromBytes")?,
            &j.undefined(),
            std::slice::from_ref(&bytes),
        )?;
    }
    j.record_static(&[("tokens", tokens), ("bytes", bytes)])
}

fn result<J: Js>(j: J, state: &J::Value, closed: bool) -> JsResult<J> {
    let [planner, index, items] = j.read_slots(state, ["planner", "index", "batch"])?;
    let totals = j.call_static(&planner, "totals", &[j.boolean(closed)])?;
    let [tokens, bytes] = j.read_slots(&totals, ["0", "1"])?;
    j.write_slot(state, "index", &j.number(j.numeric(&index).unwrap_or_default() + 1.0))?;
    j.record_static(&[
        ("batchIndex", index),
        ("items", items),
        ("estimatedTokens", tokens),
        ("bytes", bytes),
    ])
}
fn append<J: Js>(j: J, state: &J::Value, item: J::Value) -> JsResult<J> {
    j.call_static(&j.get_static(state, "batch")?, "push", &[item])?;
    Ok(j.undefined())
}
pub(super) fn open<J: Js>(j: J, state: J::Value) -> JsResult<J> {
    j.write_slot(&state, "index", &j.number(0.0))?;
    j.write_slot(&state, "batch", &j.array(&[])?)?;
    let offer = bind_callback(j, &state, move |[state, item, _]| {
        let [host, estimate, planner] = j.read_slots(&state, ["host", "estimate", "planner"])?;
        let measured = measure(j, &host, item.clone(), estimate)?;
        let sizes = j.read_slots(&measured, ["tokens", "bytes"])?;
        if j.truthy(&j.call_static(&planner, "offer", &sizes)?) {
            return result(j, &state, true);
        }
        append(j, &state, item)
    })?;
    let resume = bind_callback(j, &state, move |[state, item, _]| {
        j.write_slot(&state, "batch", &j.array(&[])?)?;
        append(j, &state, item)
    })?;
    let finish = bind_callback(j, &state, move |[state, ..]| {
        if j.numeric(&j.get_static(&j.get_static(&state, "batch")?, "length")?) == Some(0.0) {
            return Ok(j.undefined());
        }
        result(j, &state, false)
    })?;
    j.record_static(&[("offer", offer), ("resume", resume), ("finish", finish)])
}
