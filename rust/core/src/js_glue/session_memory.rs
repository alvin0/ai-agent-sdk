use super::{
    Js, JsResult,
    callback::CallbackScope,
    promise::{Scope, promise},
    session::freeze,
    sync_policy::{self, at},
};
use crate::memory::records::prompt::{self, Rewrite};
use crate::run_engine::AttemptStatus;
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mode = js.text(&js.get(args, "0")?).unwrap_or_default();
    let target = js.get(args, "1")?;
    let detail = js.get(args, "2")?;
    let input = js.get(args, "3")?;
    let hooks = js.get(args, "5")?;
    match mode.as_str() {
        "render" => render(js, target, detail, (input, hooks)),
        "objective" => objective(js, &target, &detail, &input),
        "load" | "commit" => {
            let memory = Persistence {
                js,
                target,
                conversation: detail,
                input,
                context: js.get(args, "4")?,
                hooks,
                state: js.object()?,
                load: mode == "load",
            };
            promise(js, |scope| async move { memory.run(&scope).await })
        }
        _ => Err(js.error("TypeError", "Unknown session memory operation")),
    }
}

#[derive(Clone)]
struct Persistence<J: Js> {
    js: J,
    target: J::Value,
    conversation: J::Value,
    input: J::Value,
    context: J::Value,
    hooks: J::Value,
    state: J::Value,
    load: bool,
}

impl<J: Js> Persistence<J> {
    async fn run(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let signal = js.get_static(&self.context, "signal")?;
        let ledger = js.get_static(&self.context, "ledger")?;
        js.set_static(&self.state, "signal", &signal)?;
        js.set_static(&self.state, "ledger", &ledger)?;
        let action = if self.load { "load" } else { "commit" };
        let mut lifetime = CallbackScope::new(js);
        let callbacks = js.object()?;
        for name in [
            "logger",
            "missingLogger",
            "start",
            action,
            "materialize",
            "end",
            "aborted",
        ] {
            let persistence = self.clone();
            let callback = lifetime.function(move |[value, _, _]| persistence.effect(name, value))?;
            js.set_static(&callbacks, name, &callback)?;
        }
        let task = js.get_static(&self.hooks, "agentDefinitionTask")?;
        let pending = js.invoke(
            &task,
            &js.undefined(),
            &[
                js.string("sessionMemory"),
                js.record(&[("action", js.string(action))])?,
                callbacks,
                js.record(&[("opaqueErrors", js.boolean(true))])?,
            ],
        );
        scope.wait_result(pending).await?;
        if !self.load {
            return Ok(js.undefined());
        }
        let output = js.record(&[("state", self.get("result")?)])?;
        let memory = self.get("memory")?;
        if !js.is_undefined(&memory) {
            js.define(&output, "memory", &memory)?;
        }
        freeze(js, output)
    }

    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }

    fn effect(&self, name: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "logger" => return self.capture_logger(),
            "missingLogger" => return Err(js.error("Error", "runtime memory logger is unavailable")),
            "start" => {
                let operation = start(js, &self.get("ledger")?, value)?;
                js.set_static(&self.state, "operation", &operation)?;
            }
            "load" | "commit" => {
                let state = self.clone();
                return promise(js, |scope| async move { state.persist(&scope, name).await });
            }
            "materialize" => {
                let memory = js.call_static(
                    &js.get_static(&self.hooks, "AgentMemory")?,
                    "fromSnapshot",
                    &[js.get_static(&self.get("result")?, "snapshot")?, self.input.clone()],
                )?;
                js.set_static(&self.state, "memory", &memory)?;
            }
            "end" => self.end(value)?,
            _ => return js.get_static(&self.get("signal")?, "aborted"),
        }
        Ok(js.undefined())
    }

    fn capture_logger(&self) -> JsResult<J> {
        let js = self.js;
        let logger = js.get_static(&js.get_static(&self.get("ledger")?, "modelInvocation")?, "logger")?;
        js.set_static(&self.state, "logger", &logger)?;
        Ok(js.boolean(!js.is_undefined(&logger)))
    }

    async fn persist(&self, scope: &Scope<J>, name: &str) -> JsResult<J> {
        let js = self.js;
        let signal = self.get("signal")?;
        let logger = self.get("logger")?;
        let mut args = vec![self.conversation.clone()];
        if !self.load {
            args.push(js.record(&[
                ("snapshot", js.get_static(&self.input, "snapshot")?),
                (
                    "expectedRevision",
                    js.get_static(&js.get_static(&self.input, "state")?, "revision")?,
                ),
            ])?);
        }
        args.extend([signal, logger]);
        let result = scope.wait_result(js.call(&self.target, name, &args)).await?;
        js.set_static(&self.state, "result", &result)?;
        js.get_static(&result, "status")
    }

    fn end(&self, status: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let ledger = self.get("ledger")?;
        let operation = self.get("operation")?;
        let args = match prompt::Settlement::select(self.load, js.text(&status).as_deref()) {
            prompt::Settlement::Disabled => vec![
                operation,
                js.string(AttemptStatus::turn_failure(true, false).label()),
                js.record(&[("error", js.get_static(&self.get("result")?, "error")?)])?,
            ],
            prompt::Settlement::Loaded => vec![operation, status, js.object()?],
            prompt::Settlement::Other => vec![operation, status],
        };
        js.call_static(&ledger, "endOperation", &args)?;
        Ok(())
    }
}

fn start<J: Js>(js: J, ledger: &J::Value, action: J::Value) -> JsResult<J> {
    js.opt_call(
        ledger,
        "startOperation",
        &[
            js.string("memory"),
            js.record(&[("data", js.record(&[("action", action)])?)])?,
        ],
    )
}

/// Without a limit of its caller, `render` has the default one.
pub(super) fn render_limit<J: Js>(js: J, max: J::Value) -> JsResult<J> {
    let raw = (!js.is_undefined(&max)).then(|| js.numeric(&max).unwrap_or(f64::NAN));
    let limit = crate::memory::config::render_budget(raw).map_err(|message| js.error("RangeError", &message))?;
    Ok(js.number(limit))
}

fn render<J: Js>(js: J, memory: J::Value, max: J::Value, (accounting, hooks): (J::Value, J::Value)) -> JsResult<J> {
    let operation = start(js, &accounting, js.string("render"))?;
    let result = (|| {
        let content = js.call_static(&memory, "render", &[max])?;
        if !js.is_undefined(&operation) {
            js.opt_call(&accounting, "endOperation", &[operation.clone(), js.string("success")])?;
        }
        let empty = js.equal(&js.get_static(&content, "length")?, &js.number(0.0));
        let Some(producer) = prompt::producer(empty) else {
            return js.array(&[]);
        };
        let source = js.record(&[("kind", js.string("app")), ("producer", js.string(producer))])?;
        let block = js.record(&[("type", js.string("text")), ("text", content)])?;
        let input = js.record(&[("source", source), ("content", js.array(&[block])?)])?;
        js.array(&[js.invoke(&js.get_static(&hooks, "createUserMessage")?, &js.undefined(), &[input])?])
    })();
    match result {
        Err(error) if !js.is_undefined(&operation) => {
            let error = js.caught(error)?;
            js.opt_call(
                &accounting,
                "endOperation",
                &[operation, js.string("error"), js.record(&[("error", error.clone())])?],
            )?;
            Err(js.throw(error))
        }
        other => other,
    }
}

fn objective<J: Js>(js: J, memory: &J::Value, history: &J::Value, enabled: &J::Value) -> JsResult<J> {
    let mut entries = js.undefined();
    let messages = js.new_instance("Map", &[])?;
    let input = json!(js.equal(enabled, &js.boolean(true)));
    let result = sync_policy::agent(js, "sessionObjective", &input, |name, value| match name {
        "first" => {
            entries = js.call_static(history, "entries", &[])?;
            let predicate = js.function(move |[entry, _, _]| Ok(js.boolean(objective_prompt(js, &entry)?)))?;
            let entry = js.call_static(&entries, "find", &[predicate])?;
            if js.is_undefined(&entry) {
                return Ok(Value::Null);
            }
            let seq = js.get_static(&entry, "seq")?;
            hold_message(js, &messages, &entry, seq.clone())?;
            sync_policy::encode(js, seq)
        }
        "generation" => sync_policy::encode(js, js.call_static(history, "generation", &[])?),
        "row" => {
            let entry = at(js, &entries, value)?;
            if js.is_undefined(&entry) {
                return Ok(Value::Null);
            }
            if !objective_prompt(js, &entry)? {
                return Ok(json!({}));
            }
            let seq = js.get_static(&entry, "seq")?;
            hold_message(js, &messages, &entry, seq.clone())?;
            let op = js.get_static(&entry, "surfaceOp")?;
            let replaces = replacement(js, &op)?;
            Ok(json!({"seq": sync_policy::encode(js, seq)?, "replaces": sync_policy::encode(js, replaces)?}))
        }
        "rewrite" => {
            let mut original = Vec::new();
            for id in sync_policy::slot(&value, 0).as_array().into_iter().flatten() {
                original.push(js.call_static(&messages, "get", &[sync_policy::decode(js, id.clone())?])?);
            }
            let next = js.call_static(
                &messages,
                "get",
                &[sync_policy::decode(js, sync_policy::slot(&value, 1).clone())?],
            )?;
            js.call_static(memory, "rewriteCapturedObjective", &[js.array(&original)?, next])?;
            Ok(Value::Null)
        }
        _ => {
            let message = js.call_static(&messages, "get", &[sync_policy::decode(js, value)?])?;
            sync_policy::encode(js, js.call_static(memory, "captureOriginalObjective", &[message])?)
        }
    })?;
    let _ = result;
    Ok(js.undefined())
}

fn hold_message<J: Js>(js: J, messages: &J::Value, entry: &J::Value, seq: J::Value) -> JsResult<J> {
    js.call_static(
        messages,
        "set",
        &[seq, js.get_static(&js.get_static(entry, "event")?, "message")?],
    )
}

fn objective_prompt<J: Js>(js: J, entry: &J::Value) -> JsResult<J, bool> {
    let user = js.string("user");
    let event = js.get_static(entry, "event")?;
    let message = || js.get_static(&js.get_static(entry, "event")?, "message");
    prompt::user_prompt(
        js.equal(&js.get_static(&event, "kind")?, &user),
        || Ok(js.equal(&js.get_static(&message()?, "role")?, &user)),
        || Ok(js.equal(&js.get_static(&js.get_static(&message()?, "source")?, "kind")?, &user)),
    )
}

fn replacement<J: Js>(js: J, op: &J::Value) -> JsResult<J> {
    let selected = Rewrite::target(
        js.equal(op, &js.string("append")),
        || {
            if !js.truthy(&js.get_static(op, "targets")?) {
                return Ok::<_, J::Error>(None);
            }
            let targets = js.get_static(op, "targets")?;
            Ok(Some(js.equal(&js.get_static(&targets, "length")?, &js.number(1.0))))
        },
        || Ok(js.equal(&js.get_static(op, "from")?, &js.get_static(op, "to")?)),
    )?;
    match selected {
        Rewrite::Single => js.get_static(&js.get_static(op, "targets")?, "0"),
        Rewrite::Range => js.get_static(op, "from"),
        Rewrite::None => Ok(js.undefined()),
    }
}

/// Preserve a published reference exactly while all four public fields agree.
pub(super) fn published<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let items = js.get_static(args, "0")?;
    let identities = js.get_static(args, "1")?;
    reuse_items(js, &items, identities)
}
pub(super) fn reuse_items<J: Js>(js: J, items: &J::Value, identities: J::Value) -> JsResult<J> {
    let pick = js.function(move |[item, _, _]| {
        let prior = js.call_static(&identities, "get", &[js.get_static(&item, "id")?])?;
        if js.is_undefined(&prior) {
            return Ok(item);
        }
        for field in ["kind", "content", "createdAt", "updatedAt"] {
            if !js.equal(&js.get_static(&prior, field)?, &js.get_static(&item, field)?) {
                return Ok(item);
            }
        }
        Ok(prior)
    })?;
    js.call_static(items, "map", &[pick])
}
