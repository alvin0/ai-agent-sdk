use super::{Js, JsResult};
use std::{cell::Cell, rc::Rc};

pub(super) fn start<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let mode = js
        .get_static(&at("1")?, "mode")
        .and_then(|mode| match js.text(&mode).as_deref() {
            Some("operational" | "reliable" | "audit") => Ok(mode),
            _ => Err(js.error("TypeError", "observation delivery mode is invalid")),
        });
    let (mode, error) = match mode {
        Ok(mode) => (mode, None),
        Err(e) => (js.string("operational"), Some(js.caught(e)?)),
    };
    let resource = at("2")?;
    let resource = if js.nullish(&resource) {
        js.record_static(&[
            ("sdkName", js.string("ai-agent-sdk")),
            ("sdkVersion", at("5")?),
            ("runtime", js.string("unknown")),
        ])?
    } else {
        resource
    };
    let observer = js.record_static(&[("mode", mode), ("resource", resource)])?;
    if let Some(error) = error {
        let failure = js.invoke(&at("6")?, &js.undefined(), &[error])?;
        js.extend(&observer, &[("failure", failure.clone())])?;
    }
    js.record_static(&[
        ("agentId", at("3")?),
        ("conversationId", at("4")?),
        ("observer", observer),
    ])
}

pub(super) fn scope<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let initial = js.numeric(&js.get_static(args, "1")?).unwrap_or(f64::NAN);
    let origin = js.numeric(&js.get_static(args, "2")?).unwrap_or(f64::NAN);
    let state = Rc::new(Cell::new((initial, false)));
    let read = state.clone();
    let next = js.function(move |_| {
        let (value, closed) = read.get();
        if closed {
            return Err(js.error("RangeError", "observation sequence is closed"));
        }
        if !crate::accounting::is_safe_integer(value) {
            return Err(js.error("RangeError", "observation sequence exhausted"));
        }
        read.set((value + 1.0, false));
        Ok(js.number(value))
    })?;
    let elapsed = js.function(move |_| {
        let now = js.call_static(&js.global_value("performance")?, "now", &[])?;
        let delta = js.numeric(&now).unwrap_or(f64::NAN) - origin;
        Ok(js.number(if delta < 0.0 { 0.0 } else { delta }))
    })?;
    let scope = js.record_static(&[("nextSequence", next), ("monotonicMs", elapsed)])?;
    let scope = js.call_static(&js.global_value("Object")?, "freeze", &[scope])?;
    let close = js.function(move |_| {
        let (value, _) = state.get();
        state.set((value, true));
        Ok(js.number(value))
    })?;
    js.record_static(&[("scope", scope), ("close", close)])
}

pub(super) fn receipts<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mut spans = Vec::new();
    let mut captures = Vec::new();
    for reply in js.elements(&js.get_static(args, "1")?)? {
        if js.has(&reply, "handle")? {
            spans.push(reply.clone());
        }
        if js.has(&reply, "eventId")? {
            captures.push(reply);
        }
    }
    js.record_static(&[("spans", js.array(&spans)?), ("captures", js.array(&captures)?)])
}

/// Stream admission cannot cross an asynchronous boundary.
pub(super) fn open_run<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let session = js.get_static(args, "1")?;
    let effects = js.get_static(args, "3")?;
    let next = js.get_static(args, "4")?;
    let promise = js.global_value("Promise")?;
    let mut packet = js.call_static(&session, "start", &[js.get_static(args, "2")?])?;
    if js.is_instance(&packet, &promise)? {
        return Err(js.error("Error", "An observed session must open synchronously"));
    }
    while js.equal(&js.get_static(&packet, "observationOpening")?, &js.boolean(true)) {
        let command = js.invoke(&next, &js.undefined(), &[packet, effects.clone()])?;
        if js.is_instance(&command, &promise)? || !js.equal(&js.get_static(&command, "kind")?, &js.string("resume")) {
            return Err(js.error("Error", "The run observation cannot wait during stream admission"));
        }
        packet = js.call_static(&session, "resume", &[js.get_static(&command, "input")?])?;
        if js.is_instance(&packet, &promise)? {
            return Err(js.error("Error", "An observed session must admit its receipt synchronously"));
        }
    }
    // A run that waits for its consumer first opens its turn in a later wave.
    let mut trace = js.get_static(&packet, "observationTraceId")?;
    if js.nullish(&trace) {
        trace = js.opt_get_static(&js.get_static(&packet, "rootCorrelation")?, "traceId")?;
    }
    let trace = if js.nullish(&trace) {
        js.get_static(&js.get_static(args, "2")?, "reportTraceId")?
    } else {
        trace
    };
    js.array(&[trace, packet])
}
