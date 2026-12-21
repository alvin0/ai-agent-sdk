use super::{Js, JsResult, Type, callback, leaf_effect as effect, promise};
use serde_json::{Value, json};
use std::rc::Rc;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mode = js.text(&js.get(args, "0")?).unwrap_or_default();
    let logger = js.get(args, "1")?;
    if mode == "begin" {
        return begin_input(js, args, logger, [js.get(args, "4")?, js.get(args, "5")?])?.view();
    }
    let args = args.clone();
    let input = js.get(&args, "4")?;
    let signal = js.get(&args, "5")?;
    let invoke = js.get(&args, "6")?;
    let open = move || {
        begin_input(
            js,
            &args,
            logger,
            [js.get_static(&input, "family")?, js.get_static(&input, "name")?],
        )
    };
    if mode == "async" {
        return promise::promise(js, move |scope| async move {
            let operation = open()?;
            let result = run_async(&scope, &operation, &signal, &invoke).await;
            operation.handle_failure(&signal, result)
        });
    }
    let operation = open()?;
    let result = run_sync(&mode, &operation, &signal, &invoke);
    operation.handle_failure(&signal, result)
}

fn begin_input<J: Js>(js: J, args: &J::Value, logger: J::Value, identity: [J::Value; 2]) -> JsResult<J, Operation<J>> {
    let find_platform = js.get(args, "2")?;
    let platform = js.invoke(&find_platform, &js.undefined(), std::slice::from_ref(&logger))?;
    let platform = if js.nullish(&platform) {
        js.get(args, "3")?
    } else {
        platform
    };
    begin(js, logger, platform, identity)
}

fn begin<J: Js>(
    js: J,
    logger: J::Value,
    platform: J::Value,
    [family, name]: [J::Value; 2],
) -> JsResult<J, Operation<J>> {
    let facts = json!({"family": effect::encode(js, family)?, "name": effect::encode(js, name)?});
    let mut operation = Operation {
        js,
        logger,
        platform,
        terminal: Rc::default(),
        state: Value::Null,
    };
    operation.state = effect::leaf(js, "capabilityStart", &facts, |kind, payload| {
        operation.effect(kind, &payload, &js.undefined())
    })?;
    Ok(operation)
}

fn check_abort<J: Js>(js: J, signal: &J::Value) -> JsResult<J, ()> {
    if !js.nullish(signal) {
        js.call_static(signal, "throwIfAborted", &[])?;
    }
    Ok(())
}

async fn run_async<J: Js>(
    scope: &promise::Scope<J>,
    operation: &Operation<J>,
    signal: &J::Value,
    invoke: &J::Value,
) -> JsResult<J> {
    let js = operation.js;
    check_abort(js, signal)?;
    let value = callback::call_value(js, scope, "coreCapabilityOperation", || {
        js.invoke(invoke, &js.undefined(), &[])
    })
    .await?;
    check_abort(js, signal)?;
    operation.finish("success", js.undefined())?;
    Ok(value)
}

fn run_sync<J: Js>(mode: &str, operation: &Operation<J>, signal: &J::Value, invoke: &J::Value) -> JsResult<J> {
    let js = operation.js;
    check_abort(js, signal)?;
    let mut output = js.undefined();
    effect::leaf(js, "capabilityInvoke", &Value::Null, |_, _| {
        output = js.invoke(invoke, &js.undefined(), &[])?;
        Ok(Value::Null)
    })?;
    if mode == "maybe" && matches!(js.type_of(&output), Type::Object | Type::Function) {
        let then = js.get_static(&output, "then")?;
        if js.type_of(&then) == Type::Function {
            return settle_thenable(operation.clone(), signal.clone(), output, then);
        }
    }
    operation.finish("success", js.undefined())?;
    Ok(output)
}

fn settle_thenable<J: Js>(operation: Operation<J>, signal: J::Value, value: J::Value, then: J::Value) -> JsResult<J> {
    let js = operation.js;
    let pending = promise::Deferred::new(js)?;
    if let Err(error) = js.invoke(&then, &value, &[pending.resolve, pending.reject.clone()]) {
        js.invoke(&pending.reject, &js.undefined(), &[js.caught(error)?])?;
    }
    let success = {
        let operation = operation.clone();
        let signal = signal.clone();
        js.function(move |[value, _, _]| {
            if aborted(js, &signal)? {
                operation.finish("aborted", js.undefined())?;
                check_abort(js, &signal)?;
            }
            operation.finish("success", js.undefined())?;
            Ok(value)
        })?
    };
    let failure = js.function(move |[error, _, _]| operation.handle_failure(&signal, Err(js.throw(error))))?;
    js.call_static(&pending.promise, "then", &[success, failure])
}

fn aborted<J: Js>(js: J, signal: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(&js.opt_get_static(signal, "aborted")?, &js.boolean(true)))
}

#[derive(Clone)]
struct Operation<J: Js> {
    js: J,
    logger: J::Value,
    platform: J::Value,
    terminal: Rc<std::cell::Cell<bool>>,
    state: Value,
}

impl<J: Js> Operation<J> {
    fn view(self) -> JsResult<J> {
        let js = self.js;
        let method = |status| {
            let operation = self.clone();
            js.function(move |[error, _, _]| {
                operation.finish(status, error)?;
                Ok(js.undefined())
            })
        };
        effect::freeze(
            js,
            js.record(&[
                ("success", method("success")?),
                ("fail", method("error")?),
                ("abort", method("aborted")?),
            ])?,
        )
    }

    fn handle_failure(&self, signal: &J::Value, result: JsResult<J>) -> JsResult<J> {
        let js = self.js;
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                let reason = js.caught(error)?;
                if aborted(js, signal)? {
                    self.finish("aborted", js.undefined())?;
                } else {
                    self.finish("error", reason.clone())?;
                }
                Err(js.throw(reason))
            }
        }
    }

    fn finish(&self, status: &str, error: J::Value) -> JsResult<J, ()> {
        let input = json!({"state": &self.state, "terminal": self.terminal.get(), "status": status});
        effect::leaf(self.js, "capabilityEnd", &input, |kind, payload| {
            self.effect(kind, &payload, &error)
        })?;
        Ok(())
    }

    fn effect(&self, kind: &str, payload: &Value, error: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "randomId" => effect::encode(js, js.call_static(&self.platform, "randomHex", &[js.number(16.0)])?),
            "clock" => effect::encode(js, js.call_static(&self.platform, "monotonicNow", &[])?),
            "markTerminal" => {
                self.terminal.set(true);
                Ok(Value::Null)
            }
            "ownError" => {
                if js.type_of(error) != Type::Object {
                    return Ok(Value::Null);
                }
                let descriptor = js.call_static(
                    &js.global_value("Object")?,
                    "getOwnPropertyDescriptor",
                    &[error.clone(), effect::decode(js, payload)?],
                )?;
                let value = js.opt_get_static(&descriptor, "value")?;
                if js.type_of(&value) == Type::String {
                    effect::encode(js, value)
                } else {
                    Ok(Value::Null)
                }
            }
            "log" => {
                let level = payload.get("level").and_then(Value::as_str).unwrap_or("info");
                let message = effect::decode(js, payload.get("message").unwrap_or(&Value::Null))?;
                let fields = effect::decode(js, payload.get("fields").unwrap_or(&Value::Null))?;
                if let Err(error) = js.call(&self.logger, level, &[message, fields]) {
                    let _ = js.caught(error);
                }
                Ok(Value::Null)
            }
            _ => Err(js.error("TypeError", "Unknown Core capability effect")),
        }
    }
}
