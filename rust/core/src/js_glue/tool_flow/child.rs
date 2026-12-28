//! Drive a nested program until the first actual suspension or terminal packet.
use super::*;
use crate::js_glue::{iterable::for_each, promise::race_abort};

struct Child<J: Js> {
    js: J,
    host: J::Value,
    port: J::Value,
    step: Option<[J::Value; 2]>,
    cap: J::Value,
    publication: J::Value,
}

impl<J: Js> Child<J> {
    fn new(js: J, host: J::Value) -> JsResult<J, Self> {
        let port = js.get_object_static(&host, "port")?;
        let cap = js.get_object_static(&port, "capabilities")?;
        let publication = js.get_object_static(&port, "publication")?;
        Ok(Self {
            js,
            host,
            port,
            step: None,
            cap,
            publication,
        })
    }
    fn methods(&self, key: &'static str) -> JsResult<J, [J::Value; 7]> {
        let js = self.js;
        let json = live(js, "JSON")?;
        let parse = js.get_static(&json, "parse")?;
        let binding = js.get_static(&self.port, "binding")?;
        let method = js.get_static(&binding, key)?;
        let id = js.get_static(&self.port, "id")?;
        let encoder = live(js, "JSON")?;
        let stringify = js.get_static(&encoder, "stringify")?;
        Ok([json, parse, binding, method, id, encoder, stringify])
    }
    fn resume(&mut self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let observe = self.step.is_none();
        let [json, parse, binding, method, id, encoder, stringify] = if observe {
            js.read_slots(
                &js.get_static(&self.host, "observationCall")?,
                ["0", "1", "2", "3", "4", "5", "6"],
            )?
        } else {
            self.methods("resumeProgramChild")?
        };
        let publication = &self.publication;
        let data = if let Some([child, ticket]) = self.step.take() {
            js.call_static(&self.host, "step", &[child, ticket, value])?
        } else {
            let receipts = js.call_static(&self.host, "observationReceipts", &[value])?;
            // run-child-delivery.ts:31
            let stamp = if js.nullish(publication) {
                js.undefined()
            } else {
                js.call_labeled(publication, ("stamp", "publication?.stamp"), &[])?
            };
            js.record_static(&[("observation", receipts), ("stamp", stamp)])?
        };
        let request = js
            .invoke(&stringify, &encoder, &[data])
            .or_else(|err| js.member_failure(&stringify, "JSON.stringify", err))?;
        let reply = if observe {
            js.invoke(&method, &binding, &[id, request])
                .or_else(|err| js.member_failure(&method, "binding.observeProgramChild", err))?
        } else {
            let stamp = if js.is_undefined(publication) {
                js.undefined()
            } else {
                let json = live(js, "JSON")?;
                let stringify = js.get_static(&json, "stringify")?;
                // run-child-delivery.ts:41
                js.invoke(
                    &stringify,
                    &json,
                    &[js.call_labeled(publication, ("stamp", "publication.stamp"), &[])?],
                )?
            };
            js.invoke(&method, &binding, &[id, request, stamp])
                .or_else(|err| js.member_failure(&method, "binding.resumeProgramChild", err))?
        };
        js.invoke(&parse, &json, &[reply])
            .or_else(|err| js.member_failure(&parse, "JSON.parse", err))
    }
    fn dispatch(&mut self, packet: &J::Value, kind: &str) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let publication = &self.publication;
        // run-child-delivery.ts:16-38
        match kind {
            "streamed" => {
                if !js.nullish(publication) {
                    js.opt_call_labeled(publication, ("notifyStream", "publication?.notifyStream"), &[])?;
                }
            }
            "observed" => for_each(js, &js.get_static(packet, "forgetSpans")?, |span| {
                let observer = js.opt_get_static(publication, "observation")?;
                if !js.nullish(&observer) {
                    js.call_labeled(
                        &observer,
                        ("forgetSpan", "publication?.observation?.forgetSpan"),
                        &[span],
                    )?;
                }
                Ok(())
            })?,
            "observe" => {
                let observer = js.opt_get_static(publication, "observation")?;
                if js.is_undefined(&observer) {
                    return Err(js.error("Error", "Missing program observation capability"));
                }
                let spans = js.get_static(packet, "forgetSpans")?;
                for_each(js, &if js.nullish(&spans) { js.array(&[])? } else { spans }, |span| {
                    js.call_labeled(&observer, ("forgetSpan", "observer.forgetSpan"), &[span])
                        .map(drop)
                })?;
                let dispatch = js.get_static(&observer, "dispatch")?;
                let actions = js.get_static(packet, "observations")?;
                let replies = js
                    .invoke(&dispatch, &observer, &[actions])
                    .or_else(|err| js.member_failure(&dispatch, "observer.dispatch", err))?;
                // run-child-delivery.ts:30 evaluates the callees before even
                // checking replies instanceof Promise. Retain their receivers too.
                let methods = self.methods("observeProgramChild")?;
                js.write_slot(&self.host, "observationCall", &js.array(&methods)?)?;
                return Ok(Some(replies));
            }
            _ => {
                let step = js.get_static(packet, "step")?;
                let [child, ticket, effect] = js.read_slots(&step, ["child", "ticket", "effect"])?;
                self.step = Some([child, ticket]);
                return js
                    .call_static(
                        &self.host,
                        "performChild",
                        &[effect, self.cap.clone(), js.get_static(&self.port, "observeWait")?],
                    )
                    .map(Some);
            }
        }
        Ok(None)
    }
    /// The end of the program cuts off this step. Its callback then gets the teardown allowance.
    fn bounded(&self, pending: J::Value, packet: &J::Value) -> JsResult<J> {
        let js = self.js;
        let effect = js.get_static(&js.get_static(packet, "step")?, "effect")?;
        let kind = js.text(&js.get_static(&effect, "kind")?).unwrap_or_default();
        let state = js.get_static(&self.cap, "state")?;
        let signal = attachment::children(js, &state)?;
        let race = race_abort(js, &pending, signal.clone(), "the program ended").or_else(|aborted| {
            let promise = live(js, "Promise")?;
            js.call_static(&promise, "reject", &[js.caught(aborted)?])
        })?;
        let stopped = js.record_static(&[
            ("state", state),
            ("signal", signal),
            ("pending", pending),
            ("stage", js.string(stage(&kind))),
            ("name", js.get_static(&self.host, "name")?),
        ])?;
        let late = bind_shared(js, "child-late", &stopped, late)?;
        js.call_static(&race, "catch", &[late])
    }
    fn pause(&mut self, mut value: J::Value, packet: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut saved = js.undefined();
        if self.step.is_some() {
            value = self.bounded(value, packet)?;
        }
        if let Some(pair) = self.step.take() {
            saved = js.array(&pair)?;
        }
        js.define(&self.host, "pausedStep", &saved)?;
        js.record_static(&[("done", js.boolean(false)), ("pending", value)])
    }
    fn advance(
        &mut self,
        packet: &mut J::Value,
        kind: &str,
        resumed: Option<J::Value>,
    ) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let next = if let Some(value) = resumed {
            let saved = js.get_static(&self.host, "pausedStep")?;
            if !js.is_undefined(&saved) {
                self.step = Some(js.read_slots(&saved, ["0", "1"])?);
            }
            self.resume(value)?
        } else if let Some(value) = self.dispatch(packet, kind)? {
            if js.is_instance(&value, &live(js, "Promise")?)? {
                return self.pause(value, packet).map(Some);
            }
            self.resume(value)?
        } else {
            js.get_static(packet, "output")?
        };
        *packet = next;
        Ok(None)
    }
}

/// The part of a tool call that an effect of a child belongs to.
fn stage(kind: &str) -> &'static str {
    match kind {
        "prepare" | "authorize" => "authorization",
        "checkpoint" => "checkpoint",
        "review" => "finalization",
        _ => "execution",
    }
}

fn late<J: Js>(js: J, [stopped, error, _]: [J::Value; 3]) -> JsResult<J> {
    let [state, signal, pending] = js.read_slots(&stopped, ["state", "signal", "pending"])?;
    if !js.truthy(&js.get_static(&signal, "aborted")?) {
        return Err(js.throw(error));
    }
    let teardown = js.get_static(&js.get_static(&state, "input")?, "teardownMs")?;
    let policy = js.get_static(&state, "policy")?;
    let stage = js.text(&js.get_static(&stopped, "stage")?);
    let chain = if stage.as_deref() == Some("authorization") && !js.nullish(&policy) {
        // The chain of the callbacks runs on to its end.
        js.call_static(&policy, "close", &[js.get_static(&signal, "reason")?])?
    } else {
        js.undefined()
    };
    let open = js.array(&[pending, chain])?;
    let pending = js.call_static(&live(js, "Promise")?, "allSettled", &[open])?;
    js.write_slot(&stopped, "pending", &pending)?;
    let settled = js.call_static(&state, "settlesWithin", &[pending, teardown])?;
    let ended = bind_shared(js, "child-deaf", &stopped, deaf)?;
    js.call_static(&settled, "then", &[ended])
}

/// A callback that ignores the end of its program ends the run.
fn deaf<J: Js>(js: J, [stopped, settled, _]: [J::Value; 3]) -> JsResult<J> {
    if !js.truthy(&settled) {
        let [state, signal, name, stage] = js.read_slots(&stopped, ["state", "signal", "name", "stage"])?;
        let teardown = js.get_static(&js.get_static(&state, "input")?, "teardownMs")?;
        let reason = js.get_static(&signal, "reason")?;
        let error = js.call_static(&state, "stageTeardown", &[teardown, name, stage, reason])?;
        let fault = js.call_static(&state, "fault", &[error])?;
        js.set_static(&state, "deaf", &reply::thrown(js, &fault)?)?;
        return Ok(js.undefined());
    }
    let heard = bind_shared(js, "child-heard", &stopped, heard)?;
    js.call_static(&js.get_static(&stopped, "pending")?, "then", &[heard])
}

/// What the engine still counts after the end of the program: a broker that threw, or the end of the
/// callbacks behind the body.
fn heard<J: Js>(js: J, [stopped, settled, _]: [J::Value; 3]) -> JsResult<J> {
    let [step, chain] = js.read_slots(&settled, ["0", "1"])?;
    if js.text(&js.get_static(&stopped, "stage")?).as_deref() == Some("finalization") {
        return js.get_static(&step, "value");
    }
    let chain = js.get_static(&chain, "value")?;
    if !js.is_array(&chain)? {
        return Ok(js.undefined());
    }
    for row in js.elements(&chain)? {
        let receipt = js.get_static(&row, "value")?;
        if js.text(&js.opt_get_static(&receipt, "kind")?).as_deref() == Some("failure") {
            return js.record_static(&[("kind", js.string("authorized")), ("replies", js.array(&[receipt])?)]);
        }
    }
    Ok(js.undefined())
}

pub(super) fn drive<J: Js>(js: J, [host, value, resumed]: [J::Value; 3]) -> JsResult<J> {
    let mut child = Child::new(js, host)?;
    let mut answer = js.truthy(&resumed).then_some(value);
    let mut packet = js.get_object_static(&child.host, "packet")?;
    loop {
        let kind = if answer.is_none() {
            js.text(&js.get_static(&packet, "kind")?).unwrap_or_default()
        } else {
            String::new()
        };
        if matches!(kind.as_str(), "completed" | "rejected" | "fatal" | "toolFailed") {
            let result = program::result(js, [child.host, packet, child.port])?;
            return js.record_static(&[("done", js.boolean(true)), ("value", result)]);
        }
        if let Some(step) = child.advance(&mut packet, &kind, answer.take())? {
            return Ok(step);
        }
    }
}
