//! Project the Rust ring in order without replacing a previously returned
//! event. The two JS maps hold references only, not retention policy.
use super::{Js, JsResult};
use crate::js_glue::{Type, iterable};
use std::slice::from_ref;

pub(super) fn project<J: Js>(js: J, state: &J::Value, queue: J::Value) -> JsResult<J> {
    let get = |key| js.get_static(state, key);
    let text = js.call_static(&queue, "apply", &[js.string("localSnapshot"), js.string("null")])?;
    let packet = js.call_static(state, "parse", &[text])?;
    let items = js.elements(&js.get_static(&packet, "events")?)?;
    let slots = js.elements(&js.get_static(&packet, "slots")?)?;
    let references = get("references")?;
    let published = get("published")?;
    let retained = js.new_instance("Map", &[])?;
    let mut rows = Vec::with_capacity(items.len());
    for (offset, item) in items.into_iter().enumerate() {
        if js.type_of(&item) == Type::Number {
            let reference = js.call_static(&references, "get", &[item])?;
            if !js.truthy(&reference) {
                return Err(js.throw(js.construct(&get("DeliveryDataError")?, &[])?));
            }
            rows.push(reference);
            continue;
        }
        let slot = slots.get(offset).cloned().unwrap_or_else(|| js.undefined());
        let mut event = js.call_static(&published, "get", from_ref(&slot))?;
        if js.is_undefined(&event) {
            js.call_static(
                &js.global_value("Object")?,
                "setPrototypeOf",
                &[js.get_static(&item, "correlation")?, js.null()],
            )?;
            let row = js.object()?;
            js.spread(&row, item)?;
            js.set_static(&row, "resource", &get("resource")?)?;
            event = super::super::live::invoke(js, (&get("performWire")?, state), "deepFreeze", &[row])?;
        }
        js.call_static(&retained, "set", &[slot, event.clone()])?;
        rows.push(event);
    }
    js.set_static(state, "published", &retained)?;
    let result = js.record_static(&[("events", js.freeze_object(js.array(&rows)?)?)])?;
    let reflect = js.global_value("Reflect")?;
    for key in ["events", "slots"] {
        js.call_static(&reflect, "deleteProperty", &[packet.clone(), js.string(key)])?;
    }
    js.spread(&result, packet)?;
    js.freeze_object(result)
}

pub(super) fn retain<J: Js>(
    js: J,
    state: &J::Value,
    (id, retired): (J::Value, J::Value),
    event: J::Value,
) -> JsResult<J> {
    let references = js.get_static(state, "references")?;
    let keys = js.call_static(&references, "keys", &[])?;
    iterable::for_each_until(js, &keys, |key| {
        if js.numeric(&key) > js.numeric(&retired) {
            return Ok(false);
        }
        js.call_static(&references, "delete", &[key])?;
        Ok(true)
    })?;
    if !js.nullish(&id) {
        js.call_static(&references, "set", &[id, event])?;
    }
    Ok(js.undefined())
}
