mod ring;
use super::{Js, JsResult};
use crate::js_glue::callback::bind_callback;

/// Use the same validated limits and envelope size as the public ring.
fn initialize<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let host = at("5")?;
    let options = at("4")?;
    let limits = js.get_static(&host, "limits")?;
    let count = |key, default| {
        let raw = js.get_static(&options, key)?;
        let value = if js.nullish(&raw) {
            js.get_static(&limits, default)?
        } else {
            raw
        };
        js.call_static(&host, "count", &[value])
    };
    let resource = at("3")?;
    let packet = js.record_static(&[
        ("resource", resource.clone()),
        ("content", js.get_static(&at("2")?, "content")?),
        ("envelope", js.call_static(&host, "envelope", &[resource])?),
        ("maxEvents", count("maxEvents", "events")?),
        ("maxBytes", count("maxBytes", "bytes")?),
    ])?;
    let text = js.call_static(&host, "stringify", &[packet])?;
    js.call_static(&at("1")?, "apply", &[js.string("initializeLocal"), text])
}

fn flush<J: Js>(js: J, pending: &J::Value, queue: &J::Value) -> JsResult<J> {
    let args = std::slice::from_ref(queue);
    let send = js.call_static(pending, "get", args)?;
    if !js.is_undefined(&send) {
        js.call_static(pending, "delete", args)?;
        js.invoke(&send, &js.undefined(), &[])?;
    }
    Ok(js.undefined())
}

pub(super) fn local<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let operation = js.text(&at("1")?).unwrap_or_default();
    let queue = at("2")?;
    let pending = at("3")?;
    let data = at("4")?;
    match operation.as_str() {
        "reserve" | "release" => {
            let current = js.call_static(&pending, "get", std::slice::from_ref(&queue))?;
            let reserve = operation == "reserve";
            if reserve != js.equal(&current, &data) {
                flush(js, &pending, &queue)?;
                if reserve {
                    js.call_static(&pending, "set", &[queue, data])?;
                }
            }
            Ok(js.undefined())
        }
        "apply" => {
            flush(js, &pending, &queue)?;
            js.invoke(&data, &js.undefined(), &[at("5")?, at("6")?])
        }
        "publish" | "capture" => {
            let host = at("5")?;
            let batch = operation == "capture";
            if !standard(js, &host)? {
                return Ok(if batch { js.undefined() } else { js.boolean(false) });
            }
            let packet = if batch {
                flush(js, &pending, &queue)?;
                js.call_static(&host, "stringify", &[data])?
            } else {
                data
            };
            let result = js.call_static(&queue, "captureLocal", &[packet])?;
            let admitted = !js.equal(&result, &js.string(""));
            if !batch {
                return Ok(js.boolean(admitted));
            }
            if !admitted {
                return Ok(js.undefined());
            }
            js.call_static(&host, "deepFreeze", &[js.call_static(&host, "parse", &[result])?])
        }

        _ => Err(js.error("TypeError", "Unknown local observation operation")),
    }
}

fn ring<J: Js>(js: J, state: &J::Value, op: &str, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let queue = at("2")?;
    let closed = js.get_static(state, "closed")?;
    if !js.is_undefined(&closed) {
        return Ok(match op {
            "record" => js.boolean(false),
            "seal" => js.undefined(),
            _ => closed,
        });
    }
    flush(js, &at("3")?, &queue)?;
    if op != "record" {
        let snapshot = ring::project(js, state, queue)?;
        if op == "seal" {
            js.set_static(state, "closed", &snapshot)?;
            for name in ["references", "published"] {
                js.call_static(&js.get_static(state, name)?, "clear", &[])?;
            }
            return Ok(js.undefined());
        }
        return Ok(snapshot);
    }
    let event = at("5")?;
    let mut bytes = js.call_static(state, "reusablePreparedEventBytes", std::slice::from_ref(&event))?;
    if js.nullish(&bytes) {
        bytes = js.call_static(state, "serializedEventBytes", std::slice::from_ref(&event))?;
    }
    let packet = js.call_static(state, "stringify", &[bytes])?;
    let text = js.call_static(&queue, "apply", &[js.string("localReference"), packet])?;
    let receipt = js.call_static(state, "parse", &[text])?;
    let id = js.get_static(&receipt, "0")?;
    let admitted = !js.nullish(&id);
    ring::retain(js, state, (id, js.get_static(&receipt, "1")?), event)?;
    Ok(js.boolean(admitted))
}

pub(super) fn bind<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |key| js.get_static(args, key);
    let host = at("5")?;
    if !standard(js, &host)? || !js.truthy(&js.call_static(&host, "isRuntimeResource", &[at("3")?])?) {
        return Ok(js.undefined());
    }
    if let Err(e) = initialize(js, args) {
        js.caught(e)?;
        return Ok(js.undefined());
    }
    let queue = at("1")?;
    js.call_static(&at("6")?, "set", &[at("7")?, queue.clone()])?;
    for name in ["published", "references"] {
        js.set_static(&host, name, &js.new_instance("Map", &[])?)?;
    }
    js.set_static(&host, "closed", &js.undefined())?;
    let data = js.array(&[js.undefined(), js.undefined(), queue, at("8")?, host.clone()])?;
    let method = |op| {
        bind_callback(js, &data, move |[data, event, _]| {
            let args = js.array(&[
                js.undefined(),
                js.undefined(),
                js.get_static(&data, "2")?,
                js.get_static(&data, "3")?,
                js.get_static(&data, "4")?,
                event,
            ])?;
            ring(js, &js.get_static(&args, "4")?, op, &args)
        })
    };
    js.record_static(&[
        ("record", method("record")?),
        ("snapshot", method("snapshot")?),
        ("seal", method("seal")?),
    ])
}

pub(super) fn standard<J: Js>(js: J, host: &J::Value) -> JsResult<J, bool> {
    let json = js.global_value("JSON")?;
    for key in ["stringify", "parse"] {
        if !js.equal(&js.get_static(host, key)?, &js.get_static(&json, key)?) {
            return Ok(false);
        }
    }
    for key in ["Object", "Array"] {
        if js.has(&js.get_static(&js.global_value(key)?, "prototype")?, "toJSON")? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Only buffer when every synchronous read can flush the pending packet.
pub(super) fn writer<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |key| js.get_static(args, key);
    if !standard(js, &at("1")?)? {
        return Ok(js.undefined());
    }
    let queue = at("2")?;
    let guards = at("3")?;
    if !js.equal(
        &js.call_static(&guards, "has", std::slice::from_ref(&queue))?,
        &js.boolean(true),
    ) {
        if !js.equal(
            &js.invoke(&at("4")?, &js.undefined(), std::slice::from_ref(&queue))?,
            &js.boolean(true),
        ) {
            return Ok(js.undefined());
        }
        js.call_static(&guards, "add", std::slice::from_ref(&queue))?;
    }
    let state = js.array(&[queue, at("5")?, at("6")?, at("1")?])?;
    let method = |key: &'static str| {
        bind_callback(js, &state, move |[data, packet, _]| {
            let get = |k| js.get_static(&data, k);
            let value = if key == "publish" { packet } else { get("2")? };
            local(
                js,
                &js.array(&[js.undefined(), js.string(key), get("0")?, get("1")?, value, get("3")?])?,
            )
        })
    };
    js.record_static(&[
        ("reserve", method("reserve")?),
        ("release", method("release")?),
        ("publish", method("publish")?),
    ])
}
