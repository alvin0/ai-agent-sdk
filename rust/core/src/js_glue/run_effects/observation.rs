use super::super::callback::bind_callback;
use super::{Js, JsResult, Type};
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

struct Observer<J: Js> {
    js: J,
    state: J::Value,
}
impl<J: Js> Observer<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }
    fn call(&self, key: &'static str, input: J::Value) -> JsResult<J> {
        self.js.invoke(&self.get(key)?, &self.js.undefined(), &[input])
    }
    fn failed(&self, action: &J::Value, cause: J::Value) -> JsResult<J> {
        let js = self.js;
        let error = self.call("safeErrorRecord", cause)?;
        if js.equal(&js.get_static(action, "kind")?, &js.string("capture")) {
            let id = js.get_static(&js.get_static(action, "event")?, "eventId")?;
            js.record_static(&[("kind", js.string("capture-failed")), ("eventId", id), ("error", error)])
        } else {
            js.record_static(&[
                ("kind", js.string("span-failed")),
                ("handle", js.get_static(action, "handle")?),
                ("error", error),
            ])
        }
    }
    fn open(&self, action: &J::Value, handle: J::Value) -> JsResult<J> {
        let js = self.js;
        let spans = self.get("spans")?;
        if js.truthy(&js.call_static(&spans, "has", std::slice::from_ref(&handle))?) {
            return Err(js.error("Error", "Observation span handle is already open"));
        }
        let input = js.get_static(action, "input")?;
        let parent = js.get_static(&input, "parent")?;
        if !js.nullish(&parent) {
            self.call("deepFreeze", parent)?;
        }
        let span = super::live::invoke(
            js,
            (&self.get("performWire")?, &self.get("port")?),
            "openSpan",
            &[input],
        )?;
        let correlation = js.get_static(&span, "correlation")?;
        let trace = js.get_static(&span, "traceparent")?;
        let end = js.get_static(&span, "end")?;
        if js.type_of(&end) != Type::Function || js.type_of(&trace) != Type::String {
            return Err(invalid(js));
        }
        let projected = correlation_data(js, &correlation)?;
        let end = js.call_static(&end, "bind", &[span])?;
        js.call_static(&spans, "set", &[handle.clone(), end])?;
        js.record_static(&[
            ("kind", js.string("open")),
            ("handle", handle),
            ("correlation", projected),
            ("traceparent", trace),
        ])
    }
    fn end(&self, action: &J::Value, handle: J::Value) -> JsResult<J> {
        let js = self.js;
        let spans = self.get("spans")?;
        let key = std::slice::from_ref(&handle);
        let end = js.call_static(&spans, "get", key)?;
        js.call_static(&spans, "delete", key)?;
        if !js.nullish(&end) {
            js.invoke(
                &end,
                &js.undefined(),
                &[
                    js.get_static(action, "status")?,
                    js.get_static(action, "endedAt")?,
                    js.get_static(action, "monotonicMs")?,
                ],
            )?;
        }
        js.record_static(&[("kind", js.string("end")), ("handle", handle)])
    }
    fn capture(&self, action: J::Value) -> JsResult<J> {
        let js = self.js;
        let event = self.call("deepFreeze", js.get_static(&action, "event")?)?;
        let event_id = || js.get_static(&event, "eventId");
        let port = self.get("port")?;
        if !js.truthy(&js.get_static(&action, "checkpoint")?) {
            return capture_receipt(
                js,
                event_id()?,
                super::live::invoke(js, (&self.get("performWire")?, &port), "capture", &[event])?,
            );
        }
        let checkpoint = js.get_static(&port, "checkpoint")?;
        if js.is_undefined(&checkpoint) {
            let id = event_id()?;
            let rejected = js.record_static(&[
                ("eventId", event_id()?),
                ("status", js.string("rejected")),
                ("durable", js.boolean(false)),
                ("boundary", js.string("none")),
                ("reason", js.string("exporter-unavailable")),
            ])?;
            return capture_receipt(js, id, rejected);
        }
        let pending = super::live::invoke(
            js,
            (&self.get("performWire")?, &port),
            "checkpoint",
            std::slice::from_ref(&event),
        )?;
        let promise = js.call_static(&js.global_value("Promise")?, "resolve", &[pending])?;
        let accept = bind_callback(js, &event, move |[event, receipt, _]| {
            capture_receipt(js, js.get_static(&event, "eventId")?, receipt)
        })?;
        let held = js.record_static(&[("state", self.state.clone()), ("action", action)])?;
        let reject = bind_callback(js, &held, move |[held, error, _]| {
            Observer {
                js,
                state: js.get_static(&held, "state")?,
            }
            .failed(&js.get_static(&held, "action")?, error)
        })?;
        js.call_static(&promise, "then", &[accept, reject])
    }
}

fn invalid<J: Js>(js: J) -> J::Error {
    js.error("TypeError", "observation backend returned an invalid run span")
}

fn correlation_data<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let mut fields = Vec::new();
    let captured = [
        "traceId",
        "spanId",
        "parentSpanId",
        "runId",
        "conversationId",
        "sessionId",
        "turnId",
        "modelCallId",
        "attemptId",
        "toolCallId",
        "providerRequestId",
    ]
    .into_iter()
    .map(|key| js.get_static(value, key).map(|field| (key, field)))
    .collect::<Result<Vec<_>, _>>()?;
    for (key, field) in captured {
        match key {
            "traceId" | "spanId" | "runId" => {}
            "parentSpanId" if js.nullish(&field) => {
                fields.push((key, js.null()));
                continue;
            }
            "parentSpanId" => {}
            _ if js.nullish(&field) => continue,
            _ if js.equal(&field, &js.string("")) => return Err(invalid(js)),
            _ => {}
        }
        if js.type_of(&field) != Type::String {
            return Err(invalid(js));
        }
        fields.push((key, field));
    }
    js.record_static(&fields)
}

fn receipt<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if js.type_of(value) != Type::Object {
        return Ok(js.null());
    }
    let mut fields = Vec::new();
    for key in ["eventId", "status", "durable", "boundary", "reason"] {
        let v = js.get_static(value, key)?;
        let expected = if key == "durable" { Type::Boolean } else { Type::String };
        fields.push((
            key,
            if js.type_of(&v) == expected || (key == "reason" && js.is_undefined(&v)) {
                v
            } else {
                js.null()
            },
        ));
    }
    js.record_static(&fields)
}

fn capture_receipt<J: Js>(js: J, id: J::Value, value: J::Value) -> JsResult<J> {
    match receipt(js, &value) {
        Ok(row) => js.record_static(&[("kind", js.string("capture")), ("eventId", id), ("receipt", row)]),
        Err(e) => {
            js.caught(e)?;
            let error = js.record_static(&[
                ("type", js.string("TypeError")),
                ("message", js.string("observation receipt properties could not be read")),
            ])?;
            js.record_static(&[("kind", js.string("capture-failed")), ("eventId", id), ("error", error)])
        }
    }
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.record_static(&[
        ("host", js.get_static(args, "1")?),
        ("actions", js.get_static(args, "2")?),
        ("replies", js.array(&[])?),
    ])?;
    advance(js, state)
}

// A checkpoint fences every later span and capture, including their getters.
// Keep the continuation in JS-owned state so the native callback never holds
// a borrowed handle past its invocation.
fn advance<J: Js>(js: J, state: J::Value) -> JsResult<J> {
    let host = Observer {
        js,
        state: js.get_static(&state, "host")?,
    };
    let actions = js.get_static(&state, "actions")?;
    let replies = js.get_static(&state, "replies")?;
    let promise = js.global_value("Promise")?;
    let reflect = js.global_value("Reflect")?;
    loop {
        let index = js.get_static(&replies, "length")?;
        if js.equal(&index, &js.get_static(&actions, "length")?) {
            return Ok(replies);
        }
        let reply = one(js, &host, js.call_static(&reflect, "get", &[actions.clone(), index])?)?;
        if js.is_instance(&reply, &promise)? {
            let next = bind_callback(js, &state, move |[state, value, _]| {
                js.call_static(&js.get_static(&state, "replies")?, "push", &[value])?;
                advance(js, state)
            })?;
            return js.call_static(&reply, "then", &[next]);
        }
        js.call_static(&replies, "push", &[reply])?;
    }
}

fn one<J: Js>(js: J, host: &Observer<J>, action: J::Value) -> JsResult<J> {
    let handle = || js.get_static(&action, "handle");
    let result = match js.text(&js.get_static(&action, "kind")?).as_deref() {
        Some("open") => host.open(&action, handle()?),
        Some("end") => host.end(&action, handle()?),
        _ => host.capture(action.clone()),
    };
    match result {
        Ok(value) => Ok(value),
        Err(e) => host.failed(&action, js.caught(e)?),
    }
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
