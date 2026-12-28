//! Consume a whole hook wave under its existing admission ticket. All copies
//! precede any invocation. Background completions never fence foreground work.
use super::{Js, JsResult, Type, live};
use crate::js_glue::callback::bind_callback;
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction};
use serde_json::{Value, json};
pub(super) mod admission;
mod output;

struct Wave(std::vec::IntoIter<Value>);
impl HostOperation for Wave {
    type Effect = WireAction<&'static str, (Value,)>;
    type Receipt = ();
    type Output = ();
    type Error = std::convert::Infallible;
    fn resume(&mut self, (): ()) -> HostAction<Self::Effect, (), Self::Error> {
        match self.0.next() {
            Some(ticket) => HostAction::Effect(WireAction::call("handler", (ticket,))),
            None => HostAction::Finish(()),
        }
    }
}

/// The time as a run takes it.
fn stamp<J: Js>(js: J, item: &J::Value) -> JsResult<J> {
    js.call_static(&js.get_static(item, "ports")?, "runStamp", &[])
}

fn issue<J: Js>(js: J, item: &J::Value, action: &'static str) -> JsResult<J> {
    let get = |key| js.get_static(item, key);
    let scope = get("scope")?;
    let signal = js.get_static(&scope, "signal")?;
    let parameters = get("parameters")?;
    js.call_static(&js.get_static(&parameters, "foreground")?, "throwIfAborted", &[])?;
    js.call_static(&signal, "throwIfAborted", &[])?;
    let input = get("input")?;
    js.set_static(
        &input,
        "hookEventName",
        &js.get_static(&js.get_static(&parameters, "wave")?, "event")?,
    )?;
    js.set_static(&input, "signal", &signal)?;
    let value = live::invoke(js, (&get("decoder")?, &get("registration")?), action, &[input])?;
    if !matches!(js.type_of(&value), Type::Object | Type::Function)
        || js.type_of(&js.get_static(&value, "then")?) != Type::Function
    {
        return finish(js, item, value, false);
    }
    let marker = js.object()?;
    js.set_static(item, "expired", &marker)?;
    let expired = bind_callback(js, &marker, |[marker, _, _]| Ok(marker))?;
    let source = js.get(&scope, &js.text(&get("race")?).unwrap_or_default())?;
    let cancellation = js.call_static(&scope, "cancellation", &[expired, source])?;
    let race = js.call_static(
        &js.global_value("Promise")?,
        "race",
        &[js.array(&[value, cancellation])?],
    )?;
    let then = bind_callback(js, item, move |[item, value, _]| finish(js, &item, value, false))?;
    let catch = bind_callback(js, item, move |[item, _, _]| finish(js, &item, js.undefined(), true))?;
    let task = js.call_static(&race, "then", &[then])?;
    let task = js.call_static(&task, "catch", &[catch])?;
    js.call_static(&task, "finally", &[js.get_static(&scope, "close")?])
}
fn finish<J: Js>(js: J, item: &J::Value, value: J::Value, threw: bool) -> JsResult<J> {
    let get = |key| js.get_static(item, key);
    let scope = get("scope")?;
    let row = get("row")?;
    let aborted = |k| js.get_static(&js.get_static(&scope, k)?, "aborted");
    let expired = get("expired")?;
    let returned = !threw && (js.is_undefined(&expired) || !js.equal(&value, &expired));
    let output = if threw || js.truthy(&aborted("signal")?) {
        js.undefined()
    } else {
        output::project(
            js,
            &value,
            &js.get_static(&row, "fields")?,
            &js.get_static(&get("parameters")?, "retain")?,
        )?
    };
    let window = js.array(&[get("started")?, stamp(js, item)?])?;
    let result = js.record_static(&[
        ("kind", js.string("observed")),
        ("returned", js.boolean(returned)),
        ("threw", js.boolean(threw)),
        ("timedOut", aborted("timeout")?),
        ("aborted", js.get_static(&get("parent")?, "aborted")?),
        ("output", output),
        ("window", window),
    ])?;
    js.record_static(&[("id", js.get_static(&row, "id")?), ("result", result)])
}

fn selection<J: Js>(js: J, callbacks: &J::Value, parameters: &J::Value, handlers: &J::Value) -> JsResult<J, Value> {
    let encoded = js.stringify(handlers.clone())?;
    let rows: Value = serde_json::from_str(&js.text(&encoded).unwrap_or_default())
        .map_err(|_| js.error("TypeError", "Invalid lifecycle wave"))?;
    let input = json!({
        "handlers": rows,
        "foregroundAborted":js.truthy(&js.get_static(&js.get_static(parameters,"foreground")?,"aborted")?),
        "hasBackground":!js.is_undefined(&js.get_static(parameters,"background")?),
        "awaitForegroundTeardown":js.truthy(&js.get_static(parameters,"awaitForegroundTeardown")?)
    });
    let mut error = None;
    let result = crate::team::host_receipts::launch(&input, &mut |_, ids| {
        let matches = (|| {
            let mut matched = Vec::new();
            for id in ids.as_array().into_iter().flatten() {
                let registration = js.get(callbacks, &id.to_string())?;
                let matcher = js.get_static(&registration, "matcher")?;
                let test = js.new_instance(
                    "RegExp",
                    &[js.get_static(&matcher, "source")?, js.get_static(&matcher, "flags")?],
                )?;
                let subject = js.get_static(&js.get_static(parameters, "wave")?, "subject")?;
                matched.push(js.truthy(&js.call_static(&test, "test", &[subject])?));
            }
            Ok(json!(matched))
        })();
        matches.map_err(|e| {
            error = Some(e);
            crate::io::bridge::policy::Fault::new("Error", "Lifecycle matcher failed")
        })
    });
    result.map_err(|e| error.unwrap_or_else(|| js.error(e.name, &e.message)))
}

pub(super) fn run<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let callbacks = at("1")?;
    let parameters = at("2")?;
    let decoder = at("3")?;
    let handlers = js.get_static(&js.get_static(&parameters, "wave")?, "handlers")?;
    let mut selected = selection(js, &callbacks, &parameters, &handlers)?;
    let launches = selected
        .get_mut("selected")
        .and_then(Value::as_array_mut)
        .map(std::mem::take)
        .unwrap_or_default();
    let mut inputs = Vec::new();
    let packet = js.parse(
        js.string(
            &json!({"unmatched":selected.get("unmatched"),"background":selected.get("background"),"receipts":[]})
                .to_string(),
        ),
    )?;
    for _ in &launches {
        let input = js.get_static(&parameters, "payload")?;
        let copy = js.invoke(
            &js.global_value("structuredClone")?,
            &js.undefined(),
            std::slice::from_ref(inputs.first().unwrap_or(&input)),
        );
        match copy {
            Ok(value) => inputs.push(value),
            Err(e) => {
                js.caught(e)?;
                js.set_static(&packet, "background", &js.array(&[])?)?;
                js.set_static(&packet, "copyFailed", &js.boolean(true))?;
                return Ok(packet);
            }
        }
    }
    let wave = Wave(launches.into_iter());
    let promise = js.global_value("Promise")?;
    let bindings = Bindings {
        js,
        args,
        callbacks,
        parameters,
        decoder,
        handlers,
        promise,
    };
    bindings.dispatch(wave, inputs, packet)
}

struct Bindings<'a, J: Js> {
    js: J,
    args: &'a J::Value,
    callbacks: J::Value,
    parameters: J::Value,
    decoder: J::Value,
    handlers: J::Value,
    promise: J::Value,
}
impl<J: Js> Bindings<'_, J> {
    fn launch(&self, input: J::Value, key: &'static str, ticket: &Value) -> JsResult<J> {
        let js = self.js;
        let callbacks = &self.callbacks;
        let parameters = &self.parameters;
        let decoder = &self.decoder;
        let row = js.get(&self.handlers, &ticket.get("index").unwrap_or(&Value::Null).to_string())?;
        let id = js.get_static(&row, "id")?;
        let registration = js.call_static(&js.global_value("Reflect")?, "get", &[callbacks.clone(), id])?;
        let parent = js.get(
            parameters,
            ticket.get("parent").and_then(Value::as_str).unwrap_or_default(),
        )?;
        let scope = live::invoke(
            js,
            (decoder, &js.get_static(self.args, "4")?),
            "timedScope",
            &[parent.clone(), js.get_static(&row, "timeoutMs")?],
        )?;
        let item = js.record_static(&[
            ("registration", registration),
            ("parameters", parameters.clone()),
            ("decoder", decoder.clone()),
            ("input", input),
            ("scope", scope.clone()),
            ("parent", parent),
            ("row", row),
            ("ports", js.get_static(self.args, "4")?),
            (
                "race",
                js.string(ticket.get("race").and_then(Value::as_str).unwrap_or_default()),
            ),
        ])?;
        js.set_static(&item, "started", &stamp(js, &item)?)?;
        let value = match issue(js, &item, key) {
            Ok(output) => {
                if !js.is_instance(&output, &self.promise)? {
                    js.call_static(&scope, "close", &[])?;
                }
                output
            }
            Err(e) => {
                js.caught(e)?;
                js.call_static(&scope, "close", &[])?;
                finish(js, &item, js.undefined(), true)?
            }
        };
        Ok(value)
    }

    fn dispatch(&self, mut wave: Wave, inputs: Vec<J::Value>, packet: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut pending = false;
        let mut foreground = Vec::new();
        for input in inputs {
            let HostAction::Effect(WireAction::CallUser {
                key, args: (ticket,), ..
            }) = wave.resume(())
            else {
                return Err(js.error("Error", "Invalid hook ticket"));
            };
            let value = self.launch(input, key, &ticket)?;
            let asynchronous = js.is_instance(&value, &self.promise)?;
            if ticket.get("channel").and_then(Value::as_str) == Some("foreground") {
                pending |= asynchronous;
                foreground.push(value);
            } else if asynchronous {
                js.call_static(
                    &value,
                    "then",
                    &[js.get_static(&self.parameters, "completeBackground")?],
                )?;
            } else {
                js.call_static(&self.parameters, "completeBackground", &[value])?;
            }
        }
        let receipts = js.array(&foreground)?;
        if !pending {
            js.set_static(&packet, "receipts", &receipts)?;
            return Ok(packet);
        }
        let all = js.call_static(&self.promise, "all", &[receipts])?;
        let complete = bind_callback(js, &packet, move |[packet, receipts, _]| {
            js.set_static(&packet, "receipts", &receipts)?;
            Ok(packet)
        })?;
        js.call_static(&all, "then", &[complete])
    }
}
