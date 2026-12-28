//! Register hooks without serializing opaque callback handles.
use super::*;
use crate::{js_glue::iterable::for_each, tool::grant::snapshot::turn::LIFECYCLE};

fn scalar<J: Js>(js: J, v: J::Value) -> JsResult<J> {
    if js.is_undefined(&v) || matches!(js.type_of(&v), Type::String | Type::Boolean) {
        Ok(v)
    } else {
        js.object()
    }
}

/// The registrations of one event. A value that is no list is one registration.
fn rows<J: Js>(js: J, [event, rows]: [&J::Value; 2]) -> JsResult<J> {
    let known = js.text(event).is_some_and(|name| LIFECYCLE.contains(&name.as_str()));
    if !known || js.nullish(rows) {
        js.array(&[])
    } else if js.is_array(rows)? {
        Ok(rows.clone())
    } else {
        js.array(std::slice::from_ref(rows))
    }
}

// Object.entries alone skips lifecycle registrations provided by a class.
fn event_entries<J: Js>(js: J, source: J::Value) -> JsResult<J> {
    let object = live(js, "Object")?;
    let proto = js.call_static(&object, "getPrototypeOf", std::slice::from_ref(&source))?;
    let fields = if js.nullish(&proto) || js.equal(&proto, &js.get_static(&object, "prototype")?) {
        source
    } else {
        let fields = js.object()?;
        for name in LIFECYCLE {
            let value = js.get(&source, name)?;
            if !js.is_undefined(&value) {
                js.define(&fields, name, &value)?;
            }
        }
        fields
    };
    js.call_static(&object, "entries", &[fields])
}

pub(super) fn capture<J: Js>(js: J, [sources, _, _]: [J::Value; 3]) -> JsResult<J> {
    let callbacks = js.array(&[])?;
    let metadata = js.array(&[])?;
    for_each(js, &sources, |source| {
        let entries = event_entries(js, source)?;
        for_each(js, &entries, |entry| {
            let [event, listed] = js.read_slots(&entry, ["0", "1"])?;
            for_each(js, &rows(js, [&event, &listed])?, |row| {
                require_destructurable(js, &row, "onFailure", "row")?;
                let [failure, background, matcher, timeout, id] =
                    js.read_slots(&row, ["onFailure", "async", "matcher", "timeoutMs", "id"])?;
                js.call_static(&callbacks, "push", &[row])?;
                let push = js.get_static(&metadata, "push")?;
                let id = Some(id).filter(|id| js.type_of(id) == Type::String);
                let data = js.array(&[
                    event.clone(),
                    failure,
                    scalar(js, background)?,
                    scalar(js, matcher)?,
                    timeout,
                    id.unwrap_or_else(|| js.null()),
                ])?;
                js.invoke(&push, &metadata, &[data]).map(drop)
            })
        })
    })?;
    js.record_static(&[("callbacks", callbacks), ("metadata", metadata)])
}

pub(super) fn inbox<J: Js>(js: J, [state, op, value]: [J::Value; 3]) -> JsResult<J> {
    let get = |k| js.get_object_static(&state, k);
    let set = |k, v| js.write_slot(&state, k, &v);
    match js.text(&op).as_deref() {
        Some("signal") => {
            let mut controller = get("controller")?;
            if !js.truthy(&get("closed")?) && js.is_undefined(&controller) {
                controller = js.new_instance("AbortController", &[])?;
                set("controller", controller.clone())?;
            }
            js.opt_get_static(&controller, "signal")
        }
        Some("complete") => {
            if !js.truthy(&get("closed")?) {
                let mut ready = get("ready")?;
                if js.is_undefined(&ready) {
                    ready = js.array(&[])?;
                    set("ready", ready.clone())?;
                }
                js.call_static(&ready, "push", &[value])?;
            }
            Ok(js.undefined())
        }
        Some("drain") => {
            let ready = get("ready")?;
            set("ready", js.undefined())?;
            Ok(ready)
        }
        _ => {
            set("closed", js.boolean(true))?;
            let controller = get("controller")?;
            if !js.nullish(&controller) {
                // run-lifecycle-wave.ts close
                js.call_labeled(&controller, ("abort", "controller?.abort"), &[])?;
            }
            set("ready", js.undefined())?;
            Ok(js.undefined())
        }
    }
}

pub(super) fn timing<J: Js>(js: J, [options, _, _]: [J::Value; 3]) -> JsResult<J> {
    require_destructurable(js, &options, "hookTimeoutMs", "options")?;
    let [timeout, teardown] = js.read_slots(&options, ["hookTimeoutMs", "hookTeardownTimeoutMs"])?;
    let duration = if js.equal(&timeout, &js.string("auto")) {
        js.undefined()
    } else {
        timeout
    };
    js.record_static(&[("timeoutMs", duration), ("teardownMs", teardown)])
}
