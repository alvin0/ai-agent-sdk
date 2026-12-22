use super::{Delivery, Js, JsResult, Scope, bind_callback, pending_method, resolved};
use crate::js_glue::{Type, callback::callback_with};

pub(super) fn bind<J: Js>(host: &Delivery<J>, batch: J::Value, row: J::Value, resources: J::Value) -> JsResult<J> {
    let js = host.js;
    if !js.truthy(&host.call("isPreparedBatch", std::slice::from_ref(&batch))?) {
        return Err(host.invalid());
    }
    let exporter = js.get(&row, "exporter")?;
    let supported = js.get(&exporter, "supportedBoundaries")?;
    if !js.truthy(&js.call(&supported, "includes", &[js.get(&row, "boundary")?])?) {
        return Err(host.invalid());
    }
    let boundary = js.get(&row, "boundary")?;
    let exporter = js.get(&row, "exporter")?;
    let send = js.get(&exporter, "export")?;
    if js.type_of(&send) != Type::Function {
        return Err(js.error("TypeError", "Required capability method is absent"));
    }
    let abort = js.call(&js.get(&resources, "platform")?, "controller", &[])?;
    let event_id = js.function(move |[row, _, _]| js.get(&row, "eventId"))?;
    let run_id = js.function(move |[row, _, _]| js.get(&row, "runId"))?;
    let facts = js.record(&[
        ("boundary", boundary),
        ("events", js.call(&js.get(&batch, "events")?, "map", &[event_id])?),
        ("runs", js.call(&js.get(&batch, "runRecords")?, "map", &[run_id])?),
    ])?;
    let policy = js.construct(&js.get(&host.api, "CompositionAttempt")?, &[js.stringify(facts)?])?;
    let state = js.record(&[
        ("batch", batch),
        ("resources", resources),
        ("abort", abort),
        ("exporter", exporter),
        ("send", send),
        ("policy", policy),
        ("api", host.api.clone()),
    ])?;
    let output = js.object()?;
    for name in ["current", "send", "seal"] {
        let function = callback_with(js, &state, move |js, state, args| {
            let attempt = Attempt {
                host: Delivery {
                    js,
                    api: js.get(&state, "api")?,
                },
                state,
            };
            attempt.method(name, args)
        })?;
        js.set(&output, name, &function)?;
    }
    Ok(output)
}

#[derive(Clone)]
struct Attempt<J: Js> {
    host: Delivery<J>,
    state: J::Value,
}

impl<J: Js> Attempt<J> {
    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.host.js;
        match name {
            "current" => self.host.freeze(self.apply("current", self.closed()?)?),
            "seal" => {
                if js.truthy(&self.apply("seal", js.null())?) {
                    let reason = js.new_instance("Error", &[js.string("Observation delivery is closed")])?;
                    js.call(&self.get("abort")?, "abort", &[reason])?;
                }
                Ok(js.undefined())
            }
            _ => {
                let pending = self.get("pending")?;
                if !js.is_undefined(&pending) {
                    return Ok(pending);
                }
                let ready = self.apply("send", self.closed()?)?;
                if !js.nullish(&ready) {
                    return resolved(js, self.host.freeze(ready)?);
                }
                let deadline = args.first().cloned().unwrap_or_else(|| js.undefined());
                let caller = args.get(1).cloned().unwrap_or_else(|| js.undefined());
                let attempt = self.clone();
                pending_method(js, self.state.clone(), move |scope| async move {
                    attempt.run(scope, deadline, caller).await
                })
            }
        }
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.host.js.get(&self.state, key)
    }

    fn closed(&self) -> JsResult<J> {
        self.host.js.get(&self.get("resources")?, "isClosed")
    }

    fn apply(&self, name: &str, input: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let result = js.call(&self.get("policy")?, "apply", &[js.string(name), js.stringify(input)?])?;
        js.parse(result)
    }

    fn report(&self, reason: J::Value, fields: &[(&str, J::Value)]) -> JsResult<J> {
        let js = self.host.js;
        let input = js.record(&[("outcome", reason), ("closed", self.closed()?)])?;
        for (key, value) in fields {
            js.define(&input, key, value)?;
        }
        self.host.freeze(self.apply("settle", input)?)
    }

    async fn run(&self, scope: Scope<J>, deadline: J::Value, caller: J::Value) -> JsResult<J> {
        let js = self.host.js;
        let mut cancellation = js.undefined();
        let mut ack_stage = false;
        let result = async {
            let abort = js.get(&self.get("abort")?, "signal")?;
            let mut signals = vec![abort];
            if !js.is_undefined(&caller) {
                signals.push(caller);
            }
            let resources = self.get("resources")?;
            cancellation = js.call(&resources, "cancellation", &[js.array(&signals)?])?;
            let send = bind_callback(js, &self.state, move |[state, signal, _]| {
                js.invoke(
                    &js.get(&state, "send")?,
                    &js.get(&state, "exporter")?,
                    &[js.get(&state, "batch")?, signal],
                )
            })?;
            let options = js.record(&[("caller", js.get(&cancellation, "signal")?)])?;
            let pending = self
                .host
                .call("atDeadline", &[resources.clone(), deadline.clone(), send, options]);
            let value = scope.wait_result(pending).await?;
            let current = self.apply("current", self.closed()?)?;
            if js.equal(&js.get(&current, "status")?, &js.string("closed")) {
                return self.host.freeze(current);
            }
            ack_stage = true;
            let ack = self.host.call("validateDeliveryAck", &[value, self.get("batch")?])?;
            let now = js.call(&js.get(&resources, "platform")?, "monotonicNow", &[])?;
            let late = js.numeric(&now).unwrap_or(f64::NAN) >= js.numeric(&deadline).unwrap_or(f64::NAN);
            if late {
                js.call(&cancellation, "cancel", &[])?;
            }
            self.report(
                js.string("ack"),
                &[
                    ("late", js.boolean(late)),
                    ("aborted", js.get(&js.get(&cancellation, "signal")?, "aborted")?),
                    ("events", js.get(&ack, "acceptedEventIds")?),
                    ("runs", js.get(&ack, "acceptedRunIds")?),
                ],
            )
        }
        .await;
        let failure = if ack_stage { "invalid" } else { "failed" };
        let result = result.or_else(|error| {
            let error = js.caught(error)?;
            let reason = if js.is_instance(&error, &js.get(&self.host.api, "BoundaryFailure")?)? {
                js.get(&error, "reason")?
            } else {
                js.string(failure)
            };
            self.report(reason, &[])
        });
        js.opt_call(&cancellation, "dispose", &[])?;
        result
    }
}
