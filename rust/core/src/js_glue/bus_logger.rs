use super::{
    Js, JsResult,
    callback::callback_with,
    composition::{from_host, to_host},
    leaf_effect::observation,
    sync_policy::{overlay, text},
};
use serde_json::{Value, json};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let target = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let hooks = js.get(args, "2")?;
    let context = resolve_context(js, &hooks, &target, &input)?;
    let fields = merge(js, &hooks, js.undefined(), js.opt_get(&input, "fields")?)?;
    let data = js.record(&[("target", target), ("context", context), ("hooks", hooks)])?;
    build(js, &data, fields)
}

fn resolve_context<J: Js>(js: J, hooks: &J::Value, target: &J::Value, input: &J::Value) -> JsResult<J> {
    let invocation = js.opt_get(input, "invocation")?;
    let scope = coalesce(js, js.opt_get(&invocation, "scope")?, || {
        invoke(js, hooks, "createObservationRunScope", &[])
    })?;
    let supplied = coalesce(js, js.opt_get(input, "correlation")?, || {
        js.opt_get(&invocation, "correlation")
    })?;
    let correlation = resolve_correlation(js, hooks, supplied, &scope)?;
    let resource = coalesce(js, js.opt_get(input, "resource")?, || {
        coalesce(js, js.opt_get(&invocation, "resource")?, || js.get(target, "resource"))
    })?;
    js.record(&[("correlation", correlation), ("resource", resource), ("scope", scope)])
}

fn resolve_correlation<J: Js>(js: J, hooks: &J::Value, input: J::Value, scope: &J::Value) -> JsResult<J> {
    let complete = observation(js, "loggerCorrelation", &Value::Null, |_, key| {
        Ok(json!(
            !js.is_undefined(&js.opt_get(&input, key.as_str().unwrap_or_default())?)
        ))
    })?;
    if complete == Value::Bool(true) {
        return Ok(input);
    }
    let id = coalesce(js, js.opt_get(&input, "runId")?, || {
        invoke(js, hooks, "createOperationId", &[])
    })?;
    let span = invoke(
        js,
        hooks,
        "createCoreSpan",
        &[js.record(&[
            ("name", js.string("sdk.integration.request")),
            ("runId", id),
            ("startedAt", invoke(js, hooks, "observationTimestamp", &[])?),
            ("monotonicMs", js.call(scope, "monotonicMs", &[])?),
        ])?],
    )?;
    js.get(&span, "correlation")
}

fn build<J: Js>(js: J, data: &J::Value, bound: J::Value) -> JsResult<J> {
    let state = js.record(&[("data", data.clone()), ("bound", bound)])?;
    let logger = js.object()?;
    for level in crate::composition::logger::LEVELS {
        let log = callback_with(js, &state, move |js, state, args| {
            let logger = Logger { js, state };
            logger.log(level, arg(js, args, 0), arg(js, args, 1))
        })?;
        js.set(&logger, level, &log)?;
    }
    let child = callback_with(js, &state, |js, state, args| {
        let logger = Logger { js, state };
        let fields = logger.merge(arg(js, args, 0))?;
        build(js, &logger.get("data")?, fields)
    })?;
    js.set(&logger, "child", &child)?;
    Ok(logger)
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

struct Logger<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Logger<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn data(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("data")?, key)
    }

    fn merge(&self, fields: J::Value) -> JsResult<J> {
        merge(self.js, &self.data("hooks")?, self.get("bound")?, fields)
    }

    fn log(&self, level: &str, message: J::Value, fields: J::Value) -> JsResult<J> {
        let js = self.js;
        let context = self.data("context")?;
        let target = self.data("target")?;
        let scope = js.get(&context, "scope")?;
        let hooks = self.data("hooks")?;
        let input = json!({"level":level, "message":text(js, message)?});
        let result = observation(js, "loggerEvent", &input, |kind, _| {
            let value = match kind {
                "minimum" => js.get(&target, "minimumLevel")?,
                "id" => invoke(js, &hooks, "createOperationId", &[])?,
                "sequence" => js.call(&scope, "nextSequence", &[])?,
                "timestamp" => invoke(js, &hooks, "observationTimestamp", &[])?,
                "monotonic" => js.call(&scope, "monotonicMs", &[])?,
                _ => return Err(js.error("Error", "Unknown logger effect")),
            };
            from_host(js, value)
        })?;
        if result.is_null() {
            return Ok(js.undefined());
        }
        let event = to_host(js, &result)?;
        js.set(&event, "resource", &js.get(&context, "resource")?)?;
        js.set(&event, "correlation", &js.get(&context, "correlation")?)?;
        let data = js.get(&event, "data")?;
        js.set(&data, "fields", &self.merge(fields)?)?;
        js.call(&target, "emit", &[event])?;
        Ok(js.undefined())
    }
}

fn coalesce<J: Js>(js: J, value: J::Value, default: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    if js.nullish(&value) { default() } else { Ok(value) }
}

fn invoke<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

fn merge<J: Js>(js: J, hooks: &J::Value, previous: J::Value, extra: J::Value) -> JsResult<J> {
    let fields = overlay(js, previous)?;
    js.spread(&fields, extra)?;
    let cloned = js
        .global_call("structuredClone", &[fields])
        .and_then(|value| invoke(js, hooks, "deepFreeze", &[value]));
    cloned.or_else(|error| {
        let cause = js.record(&[("cause", js.caught(error)?)])?;
        Err(js.throw(js.new_instance(
            "TypeError",
            &[js.string("logger fields must be structured-cloneable JSON"), cause],
        )?))
    })
}
