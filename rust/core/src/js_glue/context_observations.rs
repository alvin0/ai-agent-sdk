use super::{
    Js, JsResult,
    agent::overlay,
    callback::CallbackScope,
    promise::{Scope, promise},
};
use crate::memory::optimizer::{address, candidate_tool, exposures};
use std::cell::RefCell;

pub(super) fn project<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.object()?;
    for (key, slot) in [
        ("context", "0"),
        ("config", "1"),
        ("records", "2"),
        ("metrics", "3"),
        ("disposed", "4"),
        ("retrieval", "5"),
        ("hooks", "6"),
    ] {
        js.set(&state, key, &js.get_static(args, slot)?)?;
    }
    promise(
        js,
        |scope| async move { Projection { js, state }.project(&scope).await },
    )
}

#[derive(Clone)]
struct Projection<J: Js> {
    js: J,
    state: J::Value,
}
type Block<J> = (<J as Js>::Value, <J as Js>::Value, <J as Js>::Value);
struct Captured<J: Js> {
    blocks: Vec<Block<J>>,
    observations: Vec<J::Value>,
}

impl<J: Js> Projection<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }

    fn hook(&self, key: &'static str, arguments: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.get("hooks")?, key, arguments)
    }

    async fn project(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let context = self.get("context")?;
        let signal = js.get_static(&context, "signal")?;
        let (messages, captured) = self.capture(&context)?;
        let outcome = self
            .run(scope, captured.observations, signal)
            .await
            .and_then(|replacements| self.apply(replacements, &captured.blocks));
        if let Err(error) = outcome {
            let thrown = js.caught(error)?;
            if js.truthy(&js.invoke(&self.get("disposed")?, &js.undefined(), &[])?) {
                return js.get_static(&context, "messages");
            }
            return Err(js.throw(thrown));
        }
        Ok(messages)
    }

    fn capture(&self, context: &J::Value) -> JsResult<J, (J::Value, Captured<J>)> {
        let js = self.js;
        let names = js.new_instance("Map", &[])?;
        let entries = js.get_static(&js.get_static(context, "snapshot")?, "entries")?;
        for row in js.elements(&entries)? {
            let event = js.get_static(&row, "event")?;
            if js.equal(&js.get_static(&event, "kind")?, &js.string("tool-call")) {
                let id = js.global_call("String", &[js.get_static(&event, "callId")?])?;
                js.call_static(&names, "set", &[id, js.get_static(&event, "name")?])?;
            }
        }
        let captured = std::rc::Rc::new(RefCell::new(Captured {
            observations: Vec::new(),
            blocks: Vec::new(),
        }));
        let collect = captured.clone();
        let projection = self.clone();
        let mut lifetime = CallbackScope::new(js);
        let message =
            lifetime.function(move |[message, _, _]| projection.capture_message(message, &names, &collect))?;
        let messages = js.call_static(&js.get_static(context, "messages")?, "map", &[message])?;
        drop(lifetime);
        let captured = captured.replace(Captured {
            observations: Vec::new(),
            blocks: Vec::new(),
        });
        Ok((messages, captured))
    }

    fn capture_message(&self, message: J::Value, names: &J::Value, captured: &RefCell<Captured<J>>) -> JsResult<J> {
        let js = self.js;
        let copy = overlay(js, message.clone(), &[])?;
        let list = js.get_static(&message, "content")?;
        let mut output = Vec::new();
        for block in js.elements(&list)? {
            output.push(self.capture_block((&message, block), names, captured)?);
        }
        js.set(&copy, "content", &js.array(&output)?)?;
        Ok(copy)
    }

    fn capture_block(
        &self,
        (message, block): (&J::Value, J::Value),
        names: &J::Value,
        captured: &RefCell<Captured<J>>,
    ) -> JsResult<J> {
        let js = self.js;
        if !js.equal(&js.get_static(&block, "type")?, &js.string("tool-result")) {
            return Ok(block);
        }
        let id = js.global_call("String", &[js.get_static(&block, "toolCallId")?])?;
        let name = js.call_static(names, "get", std::slice::from_ref(&id))?;
        let retrieval = self.get("retrieval")?;
        let Some(name) = candidate_tool(
            (!js.nullish(&name)).then_some(name),
            || js.string(""),
            |name| js.equal(name, &retrieval),
        ) else {
            return Ok(block);
        };
        let copy = overlay(js, block.clone(), &[])?;
        let array = js.call_static(&js.global_value("Array")?, "from", &[js.get_static(&block, "content")?])?;
        js.set(&copy, "content", &array)?;
        for (index, child) in js.elements(&array)?.into_iter().enumerate() {
            if !js.equal(&js.get_static(&child, "type")?, &js.string("text")) {
                continue;
            }
            let key = key(js, message, &id, &index.to_string())?;
            let candidate = js.record(&[
                ("key", key),
                ("text", js.get_static(&child, "text")?),
                ("toolName", name.clone()),
                ("callId", id.clone()),
            ])?;
            let mut captured = captured.borrow_mut();
            captured.observations.push(candidate);
            captured
                .blocks
                .push((child, array.clone(), js.string(&index.to_string())));
        }
        Ok(copy)
    }

    async fn run(&self, scope: &Scope<J>, observations: Vec<J::Value>, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let config = self.get("config")?;
        let input = js.object()?;
        for key in [
            "threshold",
            "reductionThreshold",
            "summaryBytes",
            "fullRequests",
            "maxObservations",
        ] {
            js.set(&input, key, &js.get_static(&config, key)?)?;
        }
        js.set(
            &input,
            "hasReducer",
            &js.boolean(!js.is_undefined(&js.get_static(&config, "reducer")?)),
        )?;
        js.set(&input, "observations", &js.array(&observations)?)?;
        let callbacks = js.object()?;
        let mut lifetime = CallbackScope::new(js);
        for (effect, method) in [
            ("optimizer.readState", "readState"),
            ("optimizer.storeState", "storeState"),
            ("optimizer.metric", "metric"),
            ("optimizer.identifyLog", "identifyLog"),
            ("optimizer.save", "save"),
            ("optimizer.retained", "retained"),
            ("optimizer.reduce", "reduce"),
            ("optimizer.diagnosticLines", "diagnosticLines"),
        ] {
            let projection = self.clone();
            let signal = signal.clone();
            let invoke = lifetime.function(move |[value, _, _]| projection.effect(method, (value, signal.clone())))?;
            js.set(&callbacks, effect, &invoke)?;
        }
        scope
            .wait_result(self.hook(
                "agentTask",
                &[js.string("optimizerObservations"), input, callbacks, signal],
            ))
            .await
    }

    fn effect(&self, name: &'static str, (value, signal): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        match name {
            "readState" => {
                let records = self.get("records")?;
                js.record(&[
                    ("size", js.get_static(&records, "size")?),
                    ("record", js.call_static(&records, "get", &[value])?),
                ])
            }
            "storeState" => self.store(&value),
            "metric" => {
                let key = js.text(&value).unwrap_or_default();
                let metrics = self.get("metrics")?;
                let prior = js.numeric(&js.get(&metrics, &key)?).unwrap_or(f64::NAN);
                js.set(&metrics, &key, &js.number(prior + 1.0))?;
                Ok(js.undefined())
            }
            "identifyLog" => self.log(&value),
            "diagnosticLines" => self.hook("diagnosticLineNumbers", &[value]),
            _ => {
                let projection = self.clone();
                promise(js, |scope| async move {
                    projection.wait_effect(&scope, name, (value, signal)).await
                })
            }
        }
    }

    fn store(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        let records = self.get("records")?;
        let key = js.get_static(value, "0")?;
        let record = js.get_static(value, "1")?;
        let previous = js.call_static(&records, "get", std::slice::from_ref(&key))?;
        let previous = js.opt_get_static(&previous, "exposures")?;
        let exposures = exposures((!js.nullish(&previous)).then_some(previous), || {
            js.get_static(&record, "exposures")
        })?;
        js.set(&record, "exposures", &exposures)?;
        js.call_static(&records, "set", &[key, record])?;
        Ok(js.undefined())
    }

    fn log(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        let config = self.get("config")?;
        let log = js.opt_call(
            &config,
            "log",
            &[js.get_static(value, "0")?, js.get_static(value, "1")?],
        )?;
        if js.is_undefined(&log) {
            return Ok(log);
        }
        let result = js.record(&[("status", js.get_static(&log, "status")?)])?;
        if !js.is_undefined(&js.get_static(&log, "requiredLines")?) {
            let lines = js.call_static(
                &js.global_value("Array")?,
                "from",
                &[js.get_static(&log, "requiredLines")?],
            )?;
            js.define(&result, "requiredLines", &lines)?;
        }
        Ok(result)
    }

    async fn wait_effect(&self, scope: &Scope<J>, effect: &str, (value, signal): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let config = self.get("config")?;
        match effect {
            "save" => {
                let store = js.get_static(&config, "store")?;
                let info = js.record(&[
                    ("toolName", js.get_static(&value, "1")?),
                    ("callId", js.get_static(&value, "2")?),
                ])?;
                let result = scope
                    .wait_result(js.call_static(&store, "save", &[js.get_static(&value, "0")?, info]))
                    .await?;
                js.record(&[
                    ("locator", js.get_static(&result, "locator")?),
                    ("retrieval", js.get_static(&result, "retrieval")?),
                    ("bytes", js.get_static(&result, "bytes")?),
                ])
            }
            "retained" => {
                let store = js.get_static(&config, "store")?;
                let range = js.record(&[("offset", js.number(0.0)), ("limit", js.number(1.0))])?;
                let stored = scope
                    .wait_result(js.call_static(&store, "read", &[value, range]))
                    .await?;
                Ok(js.boolean(!js.is_undefined(&stored)))
            }
            "reduce" => {
                let log = js.get_static(&value, "1")?;
                let request = js.record(&[
                    ("text", js.get_static(&value, "0")?),
                    ("status", js.get_static(&log, "status")?),
                    ("signal", signal),
                ])?;
                let reduced = scope
                    .wait_result(self.hook(
                        "reduceEvidence",
                        &[
                            request,
                            js.get_static(&config, "reducer")?,
                            js.get_static(&log, "requiredLines")?,
                        ],
                    ))
                    .await?;
                if js.truthy(&js.get_static(&reduced, "accepted")?) {
                    js.get_static(&reduced, "text")
                } else {
                    Ok(js.null())
                }
            }
            _ => Err(js.error("Error", "Unexpected observation optimizer effect")),
        }
    }

    fn apply(&self, rows: J::Value, blocks: &[Block<J>]) -> JsResult<J, ()> {
        let js = self.js;
        for row in js.elements(&rows)? {
            let slot = super::sync_policy::encode(js, js.get_static(&row, "0")?)?
                .as_u64()
                .and_then(|slot| usize::try_from(slot).ok());
            let (block, array, key) = slot
                .and_then(|slot| blocks.get(slot))
                .ok_or_else(|| js.error("TypeError", "Invalid observation replacement"))?;
            let text = js.get_static(&row, "1")?;
            let copy = overlay(js, block.clone(), &[("text", text)])?;
            js.set(array, &js.text(key).unwrap_or_default(), &copy)?;
        }
        Ok(())
    }
}

pub(super) fn key<J: Js>(js: J, message: &J::Value, id: &J::Value, index: &str) -> JsResult<J> {
    js.call_static(
        &js.string(""),
        "concat",
        &address(
            js.get_static(message, "id")?,
            id.clone(),
            js.string(index),
            js.string(":"),
        ),
    )
}
