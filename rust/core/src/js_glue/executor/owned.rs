use super::{EffectKind, EffectPayload, Operation, Running};
use crate::{
    io::{
        Value,
        bridge::{Effect, Op},
    },
    js_glue::{Js, JsResult, executor_codec::typed_reply},
};
use std::rc::Rc;

impl<J: Js> Running<J> {
    pub(super) fn batches_completions(&self) -> bool {
        self.advance.is_some() || self.owned.borrow().is_some()
    }

    pub(super) fn abort_task(&self, reason: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if let Some(task) = self.owned.borrow().as_ref() {
            let text = js.text(&reason).unwrap_or_default();
            task.abort_json(&text)
                .map_err(|error| js.error("Error", &error.to_string()))?;
        } else {
            js.call_static(&self.task, "abort", &[reason])?;
        }
        Ok(())
    }

    pub(super) fn request_body(&self, id: u32) -> JsResult<J> {
        let js = self.js;
        let body = self.owned.borrow().as_ref().map(|task| task.request_body(id));
        match body {
            Some(Some(bytes)) => js.own_bytes(bytes),
            Some(None) => Ok(js.null()),
            None => js.call_static(&self.task, "requestBody", &[js.number(f64::from(id))]),
        }
    }

    pub(super) fn poll_owned(self: &Rc<Self>) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let completions = self
            .completions
            .take()
            .into_iter()
            .map(|reply| typed_reply(js, reply.id, reply.kind, &reply.payload).map(|value| (value, reply.head)))
            .collect::<JsResult<J, Vec<_>>>()?;
        let (step, encoding) = {
            let mut owned = self.owned.borrow_mut();
            let task = owned
                .as_mut()
                .ok_or_else(|| js.error("Error", "Rust task has already been disposed"))?;
            task.apply_wave(completions)
                .map_err(|error| js.error("Error", &error.to_string()))?;
            (task.poll(), task.utf16_transport())
        };
        let finished = step.done.is_some();
        let operations = step.ops.into_iter().map(|op| Operation::owned(op, encoding)).collect();
        self.dispatch_operations(operations, finished)?;
        step.done
            .map(|result| {
                if self.outlet.is_some() {
                    return match result {
                        Ok(_) => Ok(js.undefined()),
                        Err(error) => Err(js.throw(self.original(host_value(js, &error, encoding)?)?)),
                    };
                }
                if let Some((job, _)) = &self.retry {
                    return self.finish_retry(job, result, encoding);
                }
                let (key, value) = match result {
                    Ok(value) => ("Ok", value),
                    Err(error) => ("Err", error),
                };
                js.record_static(&[(key, host_value(js, &value, encoding)?)])
            })
            .transpose()
    }
    fn finish_retry(
        self: &Rc<Self>,
        job: &crate::js_glue::composition::RetryJob<J>,
        result: Result<Value, Value>,
        encoding: Option<bool>,
    ) -> JsResult<J> {
        let js = self.js;
        match result {
            Ok(reply) => {
                let value = host_value(js, &reply, encoding)?;
                if reply.get("phase").and_then(Value::as_str) != Some("failed") {
                    return Ok(value);
                }
                let error = js.get_static(&value, "error")?;
                if js.has(&error, "cause")? {
                    let cause = self.original(js.get_static(&error, "cause")?)?;
                    js.set_static(&error, "cause", &cause)?;
                }
                Ok(value)
            }
            Err(fault) => {
                let raw = host_value(js, &fault, encoding)?;
                let error = if fault.get("embeddingFault").is_none() {
                    self.original(raw)?
                } else if js.is_undefined(&js.get_static(&raw, "code")?) {
                    js.new_instance("Error", &[js.get_static(&raw, "message")?])?
                } else {
                    job.error(&raw, job.route()?)?
                };
                Err(js.throw(error))
            }
        }
    }
}

impl<J: Js> Operation<J> {
    fn owned(Op { id, effect }: Op, encoding: Option<bool>) -> Self {
        let kind = match effect {
            Effect::Abort(_) => EffectKind::Abort,
            Effect::DropBody => EffectKind::DropBody,
            Effect::Read { .. } => EffectKind::Read,
            Effect::ReadRun { .. } => EffectKind::ReadRun,
            Effect::Sleep { .. } => EffectKind::Sleep,
            Effect::Call { .. } => EffectKind::Call,
            Effect::CallBytes { .. } => EffectKind::CallBytes,
            Effect::Emit(_) => EffectKind::Emit,
            Effect::EmitBatch(_) => EffectKind::EmitBatch,
            Effect::Fetch { .. } => EffectKind::Fetch,
        };
        Self {
            id,
            kind,
            payload: EffectPayload::Owned(effect, encoding),
        }
    }

    pub(super) fn deliver(&self, js: J, state: &crate::js_glue::task_iterator::IteratorState<J>) -> JsResult<J, ()> {
        if let EffectPayload::Owned(Effect::EmitBatch(values), encoding) = &self.payload {
            let rows = values
                .iter()
                .map(|v| host_value(js, v, *encoding))
                .collect::<JsResult<J, Vec<_>>>()?;
            state.emit(rows, self.id);
        } else {
            state.emit(vec![self.value(js)?], self.id);
        }
        Ok(())
    }

    pub(super) fn value(&self, js: J) -> JsResult<J> {
        match &self.payload {
            EffectPayload::Legacy(payload) => Ok(payload.clone()),
            EffectPayload::Owned(Effect::Abort(value) | Effect::Emit(value), encoding) => {
                host_value(js, value, *encoding)
            }
            EffectPayload::Owned(Effect::EmitBatch(values), encoding) => {
                host_json(js, serde_json::to_string(values), *encoding)
            }
            EffectPayload::Owned(_, _) => Err(js.error("TypeError", "Expected a Rust effect value")),
        }
    }

    // The owned ticket already identifies the suspended Rust operation.
    // No second callback id or promise turn is needed for its raw reply.

    pub(super) fn callback_name(&self, js: J) -> JsResult<J> {
        match &self.payload {
            EffectPayload::Legacy(payload) => js.get(payload, "callback"),
            EffectPayload::Owned(Effect::Call { callback, .. } | Effect::CallBytes { callback, .. }, encoding) => {
                host_string(js, callback, *encoding)
            }
            EffectPayload::Owned(_, _) => Err(js.error("TypeError", "Expected a Rust callback effect")),
        }
    }

    pub(super) fn callback_value(&self, js: J) -> JsResult<J> {
        match &self.payload {
            EffectPayload::Legacy(payload) => js.get(payload, "value"),
            EffectPayload::Owned(Effect::Call { value, .. } | Effect::CallBytes { value, .. }, encoding) => {
                host_value(js, value, *encoding)
            }
            EffectPayload::Owned(_, _) => Err(js.error("TypeError", "Expected a Rust callback effect")),
        }
    }

    pub(super) fn sleep_ms(&self, js: J) -> JsResult<J> {
        match &self.payload {
            EffectPayload::Legacy(payload) => js.get(payload, "ms"),
            EffectPayload::Owned(Effect::Sleep { ms }, _) => Ok(js.number(*ms as f64)),
            EffectPayload::Owned(_, _) => Err(js.error("TypeError", "Expected a Rust sleep effect")),
        }
    }

    pub(super) fn read_limits(&self, running: &Running<J>) -> JsResult<J, (u32, Option<J::Value>)> {
        let js = running.js;
        match &self.payload {
            EffectPayload::Legacy(payload) => {
                let id = running.id(payload, "body")?;
                let limit = js.get(payload, "maxEmpty")?;
                Ok((id, (!js.is_undefined(&limit)).then_some(limit)))
            }
            EffectPayload::Owned(Effect::Read { body }, _) => Ok((*body, None)),
            EffectPayload::Owned(Effect::ReadRun { body, max_empty }, _) => {
                Ok((*body, Some(js.number(*max_empty as f64))))
            }
            EffectPayload::Owned(_, _) => Err(js.error("TypeError", "Expected a Rust read effect")),
        }
    }

    pub(super) fn has_body(&self, js: J) -> JsResult<J, bool> {
        match &self.payload {
            EffectPayload::Legacy(payload) => Ok(js.truthy(&js.get(payload, "hasBody")?)),
            EffectPayload::Owned(Effect::Fetch { has_body, .. }, _) => Ok(*has_body),
            EffectPayload::Owned(_, _) => Err(js.error("TypeError", "Expected a Rust fetch effect")),
        }
    }

    pub(super) fn request(&self, js: J, body: J::Value) -> JsResult<J> {
        let (method, url, headers) = match &self.payload {
            EffectPayload::Legacy(payload) => (
                js.get(payload, "method")?,
                js.get(payload, "url")?,
                js.get(payload, "headers")?,
            ),
            EffectPayload::Owned(
                Effect::Fetch {
                    method, url, headers, ..
                },
                encoding,
            ) => (
                host_string(js, method, *encoding)?,
                host_string(js, url, *encoding)?,
                host_json(js, serde_json::to_string(headers), *encoding)?,
            ),
            EffectPayload::Owned(_, _) => {
                return Err(js.error("TypeError", "Expected a Rust fetch effect"));
            }
        };
        js.record_static(&[("method", method), ("url", url), ("headers", headers), ("body", body)])
    }
}

fn host_string<J: Js>(js: J, value: &str, encoding: Option<bool>) -> JsResult<J> {
    if encoding.is_none() || !value.contains(crate::js_json_utf16::MARKER) {
        return Ok(js.string(value));
    }
    host_json(js, serde_json::to_string(value), encoding)
}

fn host_json<J: Js>(js: J, json: Result<String, serde_json::Error>, encoding: Option<bool>) -> JsResult<J> {
    let json = json.map_err(|error| js.error("TypeError", &error.to_string()))?;
    let json = match encoding {
        Some(join) => crate::js_json_utf16::decode_with(json, join),
        None => json,
    };
    js.parse(js.string(&json))
}

fn host_value<J: Js>(js: J, value: &Value, encoding: Option<bool>) -> JsResult<J> {
    match value {
        Value::Null => Ok(js.null()),
        Value::Bool(value) => Ok(js.boolean(*value)),
        Value::Number(value) if let Some(number) = value.as_f64() => Ok(js.number(number)),
        Value::String(value) => host_string(js, value, encoding),
        Value::Number(_) | Value::Array(_) | Value::Object(_) => host_json(js, serde_json::to_string(value), encoding),
    }
}
