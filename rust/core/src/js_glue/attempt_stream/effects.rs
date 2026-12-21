use super::State;
use crate::js_glue::{Js, JsResult, Type, promise};
use crate::{
    io::bridge::{BridgeTask, Effect, SyncEffects},
    js_glue::leaf_effect::{decode, encode},
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

/// The retry/failover task issues one operation at a time. Keep its queue,
/// completions and demand acknowledgement in this frame. No JS task wrapper,
/// host callback map or intermediate promise is needed to resume it.
pub(super) struct Stream<J: Js> {
    task: RefCell<Option<BridgeTask>>,
    ack: Cell<Option<u32>>,
    methods: HashMap<String, J::Value>,
    signal: J::Value,
}

impl<J: Js> Stream<J> {
    pub(super) fn release(&self) {
        self.task.take();
    }

    pub(super) async fn next(&self, state: &State<J>, scope: &promise::Scope<J>) -> JsResult<J, Option<Value>> {
        let js = state.js;
        let Some(mut task) = self.task.take() else {
            return Ok(None);
        };
        if let Some(id) = self.ack.take() {
            task.complete_json(id, Value::Null);
        }
        loop {
            let step = task.poll();
            if let Some(done) = step.done {
                return match done {
                    Ok(_) => Ok(None),
                    Err(err) => Err(js.throw(decode(js, &err)?)),
                };
            }
            let mut ops = step.ops.into_iter();
            let (Some(op), None) = (ops.next(), ops.next()) else {
                return Err(js.error("Error", "Expected one serial model stream effect"));
            };
            let id = op.id;
            match op.effect {
                Effect::Emit(event) => {
                    self.ack.set(Some(id));
                    self.task.replace(Some(task));
                    return Ok(Some(event));
                }
                effect => self.resume((state, scope), &task, (id, effect)).await?,
            }
        }
    }

    async fn resume(
        &self,
        (state, scope): (&State<J>, &promise::Scope<J>),
        task: &BridgeTask,
        (id, effect): (u32, Effect),
    ) -> JsResult<J, ()> {
        let js = state.js;
        match effect {
            Effect::Sleep { ms } => {
                let signal = if js.is_undefined(&self.signal) {
                    js.get_static(&js.new_instance("AbortController", &[])?, "signal")?
                } else {
                    self.signal.clone()
                };
                let wait = js.get_static(&state.hooks, "waitForTimer")?;
                let timer = [wait, signal, js.boolean(false)];
                match crate::js_glue::host_effects::timers::sleep_loop(js, scope, decode(js, &json!(ms))?, timer).await
                {
                    Ok(_) => task.complete_json(id, Value::Null),
                    Err(error) => {
                        js.caught(error)?;
                        task.fail(id, Value::Null);
                    }
                }
            }
            Effect::Call { callback, value } => {
                let reply = self.call(state, scope, (&callback, value)).await;
                match reply {
                    Ok(value) => task.complete_json(id, value),
                    Err(error) if matches!(callback.as_str(), "open" | "read") => {
                        state.thrown.replace(Some(js.caught(error)?));
                        task.fail(id, Value::Null);
                    }
                    Err(error) => return Err(error),
                }
            }
            _ => return Err(js.error("Error", "Unknown model stream effect")),
        }
        Ok(())
    }

    async fn call(
        &self,
        state: &State<J>,
        scope: &promise::Scope<J>,
        (name, value): (&str, Value),
    ) -> JsResult<J, Value> {
        let js = state.js;
        if let Some(retry) = &state.retry {
            match name {
                "random" => {
                    let sample = js.invoke(&retry.random, &js.undefined(), &[])?;
                    return encode(js, js.number(crate::js_glue::model_metadata::number(js, sample)?));
                }
                "retry" => {
                    let payload = decode(js, &value)?;
                    let failure = state.get_failure(&js.get_static(&payload, "id")?, true)?;
                    js.set_static(&payload, "failure", &failure)?;
                    retry
                        .owner
                        .observe((&retry.request, &retry.context), &retry.policy, &payload)?;
                    return Ok(Value::Null);
                }
                _ => {}
            }
        }
        if let Some(method) = self.methods.get(name) {
            let signal = js.get_static(&js.new_instance("AbortController", &[])?, "signal")?;
            let result = state.effect(&js.string(name), method, [decode(js, &value)?, signal])?;
            return encode(js, scope.wait_result(Ok(result)).await?);
        }
        match name {
            "open" => {
                state.reset(decode(js, &value)?)?;
                Ok(Value::Null)
            }
            "read" => state.read(scope, value == true).await,
            "close" => {
                state.close(scope).await?;
                Ok(Value::Null)
            }
            "failure" => state.failure(&value),
            _ => Err(js.error("Error", "Missing model stream effect")),
        }
    }
}

impl<J: Js> State<J> {
    pub(super) fn task(&self, plan: J::Value) -> JsResult<J, Stream<J>> {
        let js = self.js;
        let encoded = js.text(&js.stringify(plan)?).unwrap_or_default();
        let config = format!(r#"{{"kind":"stream","stream":{encoded}}}"#);
        // Stream randomness is an asynchronous adapter effect, never a sync dispatch.
        let sync = SyncEffects::from_dispatch(
            |_, _| Err("Unexpected stream effect".into()),
            |_| Err("Unexpected stream entropy".into()),
        );
        let task = crate::runtime::task(&config, sync).map_err(|error| js.error("Error", &error.to_string()))?;
        let mut methods = HashMap::new();
        if self.retry.is_none() {
            let effects = js.get_static(&self.adapter, "effects")?;
            let entries = js.call_static(&js.global_value("Object")?, "entries", &[effects])?;
            for item in js.elements(&entries)? {
                let name = js.text(&js.get_static(&item, "0")?).unwrap_or_default();
                methods.insert(name, js.get_static(&item, "1")?);
            }
        }
        Ok(Stream {
            task: RefCell::new(Some(task)),
            ack: Cell::default(),
            methods,
            signal: js.get_static(&self.adapter, "signal")?,
        })
    }

    fn failure(&self, payload: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let empty = payload.get("empty").and_then(Value::as_bool).unwrap_or_default();
        let id = payload.get("id");
        let failure = if empty {
            js.record(&[
                ("message", js.string("the adapter produced no chunks")),
                ("code", js.string("UNKNOWN")),
            ])?
        } else if id.is_none() {
            let thrown = self.thrown.borrow().clone().unwrap_or_else(|| js.undefined());
            let sdk_error = js.get_static(&self.hooks, "AgentSdkError")?;
            let failure = crate::js_glue::host_helpers::error_policy(
                js,
                &self.hooks,
                [js.string("modelFailure"), thrown, sdk_error],
            )?;
            crate::js_glue::leaf_effect::freeze(js, failure)?
        } else {
            let id = self.id(&decode(js, payload.get("id").unwrap_or(&Value::Null))?)?;
            let chunk = self.chunks.borrow().get(&id).cloned().unwrap_or_else(|| js.undefined());
            js.get_static(&js.get_static(&chunk, "reason")?, "failure")?
        };
        let id = self.allocate()?;
        self.failures.borrow_mut().insert(id, failure.clone());
        let code = encode(js, js.get_static(&failure, "code")?)?;
        let after = encode(js, js.get_static(&failure, "providerRetryAfterMs")?)?;
        let aborted = js.equal(
            &js.opt_get_static(&js.get_static(&self.adapter, "signal")?, "aborted")?,
            &js.boolean(true),
        );
        Ok(json!({"id":id,"code":code,"providerRetryAfterMs":after,"aborted":aborted}))
    }

    fn effect(&self, name: &J::Value, method: &J::Value, [value, signal]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        let argument = if js.type_of(&value) == Type::Object && js.has(&value, "id")? {
            let remove = js.equal(name, &js.string("retry"));
            let failure = self.get_failure(&js.get_static(&value, "id")?, remove)?;
            let record = js.object()?;
            js.spread(&record, value)?;
            js.set(&record, "failure", &failure)?;
            record
        } else if js.equal(name, &js.string("eligible")) {
            self.get_failure(&value, false)?
        } else {
            value
        };
        js.invoke(method, &js.undefined(), &[argument, signal])
    }
}
