//! Delivery batches: the Rust `deliveryBatch` policy picks, measures and identifies items while
//! the hooks prepare each event and record; any failure becomes a `DeliveryDataError`.

use super::super::{Js, JsResult, callback::bind_callback};
use super::{freeze, hook};

/// Batch IDs are `randomHex(16)`: always 32 hex characters, so the envelope size is fixed per resource.
const BATCH_ID_HEX_CHARS: usize = 32;

fn data_error<J: Js>(js: J, hooks: &J::Value) -> JsResult<J, J::Error> {
    Ok(js.throw(js.construct(&js.get(hooks, "DeliveryDataError")?, &[])?))
}

/// Wire size of a batch with no items, cached per frozen runtime resource.
pub(super) fn envelope_bytes<J: Js>(js: J, hooks: &J::Value, resource: &J::Value) -> JsResult<J> {
    if !js.truthy(&hook(js, hooks, "isRuntimeResource", std::slice::from_ref(resource))?) {
        return Err(data_error(js, hooks)?);
    }
    let sizes = js.get(hooks, "envelopeSizes")?;
    let cached = js.call(&sizes, "get", std::slice::from_ref(resource))?;
    if !js.is_undefined(&cached) {
        return Ok(cached);
    }
    let empty = js.record(&[
        ("id", js.string(&"0".repeat(BATCH_ID_HEX_CHARS))),
        ("resource", resource.clone()),
        ("events", js.array(&[])?),
        ("runRecords", js.array(&[])?),
    ])?;
    let size = hook(js, hooks, "bytes", &[empty])?;
    js.call(&sizes, "set", &[resource.clone(), size.clone()])?;
    Ok(size)
}

pub(super) fn create<J: Js>(
    js: J,
    hooks: &J::Value,
    [resource, input, platform, options]: [J::Value; 4],
) -> JsResult<J> {
    hook(js, hooks, "requireCompositionRuntime", &[])?;
    match build(js, hooks, [resource, input, platform, options]) {
        Ok(batch) => Ok(batch),
        Err(error) => {
            js.caught(error)?;
            Err(data_error(js, hooks)?)
        }
    }
}

fn build<J: Js>(js: J, hooks: &J::Value, [resource, input, platform, options]: [J::Value; 4]) -> JsResult<J> {
    if !js.truthy(&hook(js, hooks, "isRuntimeResource", std::slice::from_ref(&resource))?) {
        return Err(data_error(js, hooks)?);
    }
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("resource", resource.clone()),
        ("events", js.get(&input, "events")?),
        ("records", js.get(&input, "records")?),
        ("platform", platform),
        ("options", options),
        ("safeEvents", js.array(&[])?),
        ("runRecords", js.array(&[])?),
    ])?;
    let effect = bind_callback(js, &state, move |[state, kind, payload]| {
        effect(js, &state, &kind, payload)
    })?;
    let id = hook(
        js,
        hooks,
        "compositionPolicy",
        &[js.string("deliveryBatch"), js.null(), effect],
    )?;
    let events = freeze(js, js.get(&state, "safeEvents")?)?;
    let records = freeze(js, js.get(&state, "runRecords")?)?;
    let batch = freeze(
        js,
        js.record(&[
            ("id", id),
            ("resource", resource),
            ("events", events),
            ("runRecords", records),
        ])?,
    )?;
    js.call(&js.get(hooks, "prepared")?, "add", std::slice::from_ref(&batch))?;
    Ok(batch)
}

fn effect<J: Js>(js: J, state: &J::Value, kind: &J::Value, payload: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let resource = js.get(state, "resource")?;
    match js.text(kind).as_deref() {
        Some("option") => {
            let value = js.get(&js.get(state, "options")?, &js.text(&payload).unwrap_or_default())?;
            hook(js, &hooks, "scalar", &[value])
        }
        Some("lists") => {
            let events = hook(js, &hooks, "arrayData", &[js.get(state, "events")?, payload.clone()])?;
            let records = hook(js, &hooks, "arrayData", &[js.get(state, "records")?, payload])?;
            js.set(state, "rawEvents", &events)?;
            js.set(state, "rawRecords", &records)?;
            js.array(&[js.get(&events, "length")?, js.get(&records, "length")?])
        }
        Some("envelope") => envelope_bytes(js, &hooks, &resource),
        Some("event") => {
            let index = js
                .text(&js.call(&js.get(&payload, "0")?, "toString", &[])?)
                .unwrap_or_default();
            let raw = js.get(&js.get(state, "rawEvents")?, &index)?;
            let event = hook(
                js,
                &hooks,
                "prepareDeliveryEvent",
                &[raw, resource, js.get(&payload, "1")?],
            )?;
            js.call(&js.get(state, "safeEvents")?, "push", std::slice::from_ref(&event))?;
            let bytes = hook(js, &hooks, "preparedEventBytes", std::slice::from_ref(&event))?;
            js.record(&[("id", js.get(&event, "eventId")?), ("bytes", bytes)])
        }
        Some("record") => {
            let index = js
                .text(&js.call(&js.get(&payload, "0")?, "toString", &[])?)
                .unwrap_or_default();
            let record = js.get(&js.get(state, "rawRecords")?, &index)?;
            let measured = hook(js, &hooks, "preparedTerminalBytes", std::slice::from_ref(&record))?;
            js.call(&js.get(state, "runRecords")?, "push", std::slice::from_ref(&record))?;
            js.record(&[("id", js.get(&record, "runId")?), ("bytes", measured)])
        }
        Some("random") => js.call(&js.get(state, "platform")?, "randomHex", &[payload]),
        Some("serialized") => {
            let shape = js.record(&[
                ("id", payload),
                ("resource", resource),
                ("events", js.get(state, "safeEvents")?),
                ("runRecords", js.get(state, "runRecords")?),
            ])?;
            hook(js, &hooks, "bytes", &[shape])
        }
        _ => Ok(js.null()),
    }
}
