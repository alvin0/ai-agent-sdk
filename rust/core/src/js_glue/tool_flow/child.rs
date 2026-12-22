//! Drive a nested program until the first actual suspension or terminal packet.
use super::*;
use crate::js_glue::iterable::for_each;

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
    fn release(&self) -> JsResult<J> {
        // run-child-delivery.ts retireAround and catch
        self.js
            .call_labeled(&self.cap, ("releaseAround", "capabilities.releaseAround"), &[])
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
            "retireAround" => {
                self.release()?;
            }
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
                let saved = match self.step.take() {
                    Some(pair) => js.array(&pair)?,
                    None => js.undefined(),
                };
                js.define(&self.host, "pausedStep", &saved)?;
                return js
                    .record_static(&[("done", js.boolean(false)), ("pending", value)])
                    .map(Some);
            }
            self.resume(value)?
        } else {
            js.get_static(packet, "output")?
        };
        *packet = next;
        Ok(None)
    }
}

pub(super) fn drive<J: Js>(js: J, [host, value, resumed]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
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
        match child.advance(&mut packet, &kind, answer.take()) {
            Ok(Some(step)) => return Ok(step),
            Ok(None) => (),
            Err(error) => {
                child.release()?;
                return Err(error);
            }
        }
    }
}
pub(super) fn failure<J: Js>(js: J, [host, error, _]: [J::Value; 3]) -> JsResult<J> {
    Child::new(js, host)?.release()?;
    Err(js.throw(error))
}
