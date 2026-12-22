use crate::js_glue::{Js, JsResult, Type, callback::callback_with, provider::values::freeze};
use std::slice::from_ref;

const COUNTERS: &[&str] = &["prompt_tokens", "total_tokens"];

pub(super) fn decode<J: Js>(js: J, hooks: &J::Value, batch: J::Value, received: J::Value) -> JsResult<J> {
    let source = js.get(&received, "payload")?;
    let request_id = js.get(&received, "providerRequestId")?;
    let data = js.opt_get(&source, "data")?;
    let data = if is_array(js, &data)? {
        js.opt_get(&source, "data")?
    } else {
        js.undefined()
    };
    let count = js.get(&js.get(&batch, "items")?, "length")?;
    let shape = shape(js, &source, &data)?;
    let input = js.record(&[("count", count), ("payload", shape)])?;
    let plan = js.call(
        hooks,
        "policy",
        &[js.string("embeddingDecode"), input, js.object()?, batch.clone()],
    )?;
    let vectors = vectors(js, &batch, &data, js.get(&plan, "positions")?)?;
    let usage = usage(js, &source, &js.get(&plan, "usage")?)?;
    let result = js.record(&[("vectors", freeze(js, vectors)?)])?;
    let keys = js.call(&js.global_value("Object")?, "keys", from_ref(&usage))?;
    if !js.equal(&js.get(&keys, "length")?, &js.number(0.0)) {
        js.define(&result, "usage", &usage)?;
    }
    if !js.is_undefined(&request_id) {
        js.define(&result, "providerRequestId", &request_id)?;
    }
    let result = freeze(js, result)?;
    js.invoke(
        &js.get(hooks, "validateBatchResult")?,
        &js.undefined(),
        &[batch, result.clone()],
    )?;
    Ok(result)
}

fn is_array<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.call(&js.global_value("Array")?, "isArray", from_ref(value))?))
}

fn shape<J: Js>(js: J, source: &J::Value, data: &J::Value) -> JsResult<J> {
    let entries = if js.nullish(data) {
        js.undefined()
    } else {
        let map = js.function(move |[entry, _, _]| {
            if js.nullish(&entry) || js.type_of(&entry) != Type::Object || is_array(js, &entry)? {
                return Ok(js.null());
            }
            let index = js.get(&entry, "index")?;
            let vector = if is_array(js, &js.get(&entry, "embedding")?)? {
                js.array(&[])?
            } else {
                js.null()
            };
            js.record(&[("index", index), ("embedding", vector)])
        })?;
        js.call(data, "map", &[map])?
    };
    let usage = js.object()?;
    for &key in COUNTERS {
        if js.type_of(&js.opt_get(&js.opt_get(source, "usage")?, key)?) == Type::Number {
            js.set(&usage, key, &js.number(0.0))?;
        }
    }
    js.record(&[("data", entries), ("usage", usage)])
}

fn vectors<J: Js>(js: J, batch: &J::Value, data: &J::Value, positions: J::Value) -> JsResult<J> {
    let reflect = js.global_value("Reflect")?;
    let state = js.array(&[batch.clone(), data.clone(), reflect])?;
    let map = callback_with(js, &state, |js, state, args| {
        let [position, offset] = std::array::from_fn(|i| args.get(i).cloned().unwrap_or_else(|| js.undefined()));
        let ref_get = |target: J::Value, key: J::Value| js.call(&js.get(&state, "2")?, "get", &[target, key]);
        let items = js.get(&js.get(&state, "0")?, "items")?;
        let index = js.get(&ref_get(items, position)?, "index")?;
        let vector = js.get(&ref_get(js.get(&state, "1")?, offset)?, "embedding")?;
        let entries = crate::js_glue::iterable::collect(js, &vector)?;
        freeze(js, js.record(&[("index", index), ("values", freeze(js, entries)?)])?)
    })?;
    js.call(&positions, "map", &[map])
}

fn usage<J: Js>(js: J, source: &J::Value, mapping: &J::Value) -> JsResult<J> {
    let entries = js.call(&js.global_value("Object")?, "entries", from_ref(mapping))?;
    let map = callback_with(js, source, |js, source, args| {
        let pair = args.first().cloned().unwrap_or_else(|| js.undefined());
        let counters = js.get(&source, "usage")?;
        let value = js.call(&js.global_value("Reflect")?, "get", &[counters, js.get(&pair, "1")?])?;
        js.array(&[js.get(&pair, "0")?, value])
    })?;
    let entries = js.call(&entries, "map", &[map])?;
    js.call(&js.global_value("Object")?, "fromEntries", &[entries])
}
