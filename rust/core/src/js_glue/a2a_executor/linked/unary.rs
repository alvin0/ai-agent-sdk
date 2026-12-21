//! A synchronous packet plan for links with host-owned unary or streaming I/O.
//! No JS handles are retained by the closures, including across cancellation.
use super::{Contexts, Js, JsResult};
use crate::a2a;
use std::{cell::RefCell, rc::Rc};

type Table = Rc<RefCell<Contexts>>;

pub(super) fn prepare<J: Js>(js: J, state: &J::Value, table: Table, fallback: J::Value) -> JsResult<J> {
    let hooks = js.get_static(state, "hooks")?;
    let prepare = js.get_static(&hooks, "prepareUnary")?;
    if js.is_undefined(&prepare) {
        return Ok(fallback);
    }
    let instance = js.get_static(state, "instance")?;
    let options = js.get_static(state, "options")?;
    let mut streaming = js.get_static(&options, "streaming")?;
    if js.nullish(&streaming) {
        streaming = js.opt_get(
            &js.opt_get(&js.get(&instance, "agentCard")?, "capabilities")?,
            "streaming",
        )?;
    }

    let prepare = if js.truthy(&streaming) {
        let stream = js.get_static(&hooks, "prepareStream")?;
        if js.is_undefined(&stream) {
            return Ok(fallback);
        }
        stream
    } else {
        prepare
    };
    let limits = js.get_static(state, "limits")?;
    let limit = |name| -> JsResult<J, f64> {
        js.numeric(&js.get(&limits, name)?)
            .ok_or_else(|| js.error("TypeError", "Missing A2A link limit"))
    };
    let bounds = (limit("contextTtlMs")?, limit("maxContexts")?);
    let reserve = reservation(js, Rc::clone(&table), bounds)?;
    let request = frame(js, limit("maxRequestBytes")?)?;
    let response = finish(
        js,
        Rc::clone(&table),
        (limit("maxTransportBytes")?, limit("maxResponseBytes")?),
    )?;
    let stream = if js.truthy(&streaming) {
        stream_plan(js, Rc::clone(&table), &limits, limit("maxResponseBytes")?)?
    } else {
        js.undefined()
    };
    let release = js.function(move |[key, _, _]| {
        let key = js.text(&key).unwrap_or_default();
        table.borrow_mut().release(&key);
        Ok(js.undefined())
    })?;
    let plan = js.record_static(&[
        ("reserve", reserve),
        ("stream", stream),
        ("frame", request),
        ("finish", response),
        ("release", release),
        ("timeout", js.get(&limits, "timeoutMs")?),
    ])?;
    js.invoke(&prepare, &hooks, &[instance, options, plan, fallback])
}

fn reservation<J: Js>(js: J, table: Table, limits: (f64, f64)) -> JsResult<J> {
    js.function(move |[key, time, _]| {
        let key = js.text(&key).unwrap_or_default();
        let time = js.numeric(&time).unwrap_or_default();
        let selected = table.borrow_mut().reserve(&key, time, limits);
        match selected {
            Ok(id) => Ok(js.string(id.as_deref().unwrap_or("null"))),
            Err(()) => Err(js.error("Error", &format!("A2A link reached its {}-context limit", limits.1))),
        }
    })
}

fn frame<J: Js>(js: J, limit: f64) -> JsResult<J> {
    js.function(move |[packet, _, _]| {
        let input = js.text(&packet).unwrap_or_default();
        let encoded = a2a::unary::frame(&input).map_err(|reason| js.error("Error", &reason))?;
        // The host serializes unpaired surrogates as escapes. JS also elides
        // undefined fields, already absent from the Rust frame.
        if exceeds(encoded.len(), limit) {
            return Err(oversize(js, "request", limit));
        }
        Ok(js.string(&encoded))
    })
}

fn exceeds(bytes: usize, limit: f64) -> bool {
    u32::try_from(bytes).map_or(f64::INFINITY, f64::from) > limit
}

fn oversize<J: Js>(js: J, label: &str, limit: f64) -> J::Error {
    js.error("Error", &format!("A2A {label} exceeds the {limit}-byte limit"))
}

fn finish<J: Js>(js: J, table: Table, (wire, limit): (f64, f64)) -> JsResult<J> {
    js.function5(move |[key, encoded, raw, read, _]| {
        let size = js
            .utf8_bytes(&encoded)
            .ok_or_else(|| js.error("TypeError", "A2A value is not JSON serializable"))?;
        if size > wire {
            return Err(oversize(js, "transport response", wire));
        }
        // Read application fields only after byte admission. A peer's toJSON
        // affects the byte budget, not the semantic result.
        let packet = js.invoke(&read, &js.undefined(), &[raw])?;
        let packet = js.text(&packet).unwrap_or_default();
        let (output, id) = a2a::unary::result(&packet).map_err(|reason| js.error("Error", &reason))?;
        if exceeds(output.len(), limit) {
            return Err(oversize(js, "response", limit));
        }
        let key = js.text(&key).unwrap_or_default();
        if let Some(id) = id {
            let time = js.numeric(&super::now(js)?).unwrap_or_default();
            table.borrow_mut().record(key.clone(), id, time);
        }
        table.borrow_mut().release(&key);
        Ok(js.string(&output))
    })
}

// The reducer has already produced the frozen result. Only its byte length
// and context are needed to complete the reservation.
fn stream_plan<J: Js>(js: J, table: Table, limits: &J::Value, limit: f64) -> JsResult<J> {
    let complete = js.function(move |[key, encoded, context]| {
        let size = js
            .utf8_bytes(&encoded)
            .ok_or_else(|| js.error("TypeError", "A2A value is not JSON serializable"))?;
        if size > limit {
            return Err(oversize(js, "response", limit));
        }
        let key = js.text(&key).unwrap_or_default();
        let id = js.text(&context).unwrap_or_default();
        if id != r#""""# {
            let time = js.numeric(&super::now(js)?).unwrap_or_default();
            table.borrow_mut().record(key.clone(), id, time);
        }
        table.borrow_mut().release(&key);
        Ok(js.undefined())
    })?;
    // Admission limits are immutable for this link. Allocate only a fresh
    // reducer per reader, keeping concurrently active streams independent.
    let events = js.get_static(limits, "maxStreamEvents")?;
    let bytes = js.get_static(limits, "maxStreamBytes")?;
    let bounds = (
        js.numeric(&events).unwrap_or_default(),
        js.numeric(&bytes).unwrap_or_default(),
    );
    let send = js.function(move |[drain, args, _]| {
        super::surface_stream::run(js, args, &drain, a2a::Stream::new(bounds.0, bounds.1))
    })?;
    js.record_static(&[
        ("send", send),
        ("complete", complete),
        ("maxStreamEvents", events),
        ("maxStreamBytes", bytes),
        ("teardownTimeoutMs", js.get_static(limits, "teardownTimeoutMs")?),
    ])
}
