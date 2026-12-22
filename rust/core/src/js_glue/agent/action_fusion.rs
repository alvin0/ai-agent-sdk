use super::{Js, JsResult, overlay};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn create<J: Js>(js: J, options: &J::Value, hooks: J::Value) -> JsResult<J> {
    let steps = capture(js, options)?;
    let state = js.record(&[("steps", steps.clone()), ("hooks", hooks.clone())])?;
    let execute = bind_callback(js, &state, move |[state, args, context]| {
        promise(js, move |scope| run(js, scope, state, (args, context)))
    })?;
    let definition = js.record(&[
        ("name", js.get(options, "name")?),
        ("description", js.get(options, "description")?),
        ("parameters", js.get(options, "parameters")?),
    ])?;
    if !js.is_undefined(&js.get(options, "parse")?) {
        js.define(&definition, "parse", &js.get(options, "parse")?)?;
    }
    js.define(&definition, "execute", &execute)?;
    let tool = js.call(&hooks, "defineTool", &[definition])?;
    let names = js.function(move |[step, _, _]| js.get(&step, "tool"))?;
    let unique = js.new_instance("Set", &[js.call(&steps, "map", &[names])?])?;
    let allow = freeze(js, js.call(&js.global_value("Array")?, "from", &[unique])?)?;
    let grant = freeze(
        js,
        js.record(&[
            ("tool", js.get(options, "name")?),
            ("allow", allow),
            ("maxCalls", js.get(&steps, "length")?),
        ])?,
    )?;
    freeze(js, js.record(&[("tool", tool), ("grant", grant)])?)
}

fn capture<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let steps = js.get(options, "steps")?;
    if !js.is_array(&steps)?
        || !js
            .numeric(&js.get(&js.get(options, "steps")?, "length")?)
            .is_some_and(|length| (1.0..=64.0).contains(&length))
        || js
            .numeric(&js.get(&js.get(options, "steps")?, "length")?)
            .is_some_and(|length| length > 64.0)
    {
        return Err(js.error("RangeError", "fusion requires 1..64 steps"));
    }
    let map = js.function(move |[step, _, _]| {
        if js.type_of(&step) != Type::Object {
            return Err(js.error("TypeError", "fusion steps must be a dense list of objects"));
        }
        freeze(js, overlay(js, step, &[])?)
    })?;
    let steps = js.call(&js.global_value("Array")?, "from", &[js.get(options, "steps")?, map])?;
    let check = bind_callback(js, options, move |[options, step, _]| valid_step(js, &options, &step))?;
    if !js.truthy(&js.call(&steps, "every", &[check])?) {
        return Err(js.error(
            "TypeError",
            "fusion steps require a distinct child tool and an arguments callback",
        ));
    }
    Ok(steps)
}

fn valid_step<J: Js>(js: J, options: &J::Value, step: &J::Value) -> JsResult<J> {
    let name = js.get(step, "tool")?;
    if js.type_of(&name) != Type::String
        || !js.truthy(&js.call(&name, "trim", &[])?)
        || js.equal(&js.get(step, "tool")?, &js.get(options, "name")?)
        || js.type_of(&js.get(step, "arguments")?) != Type::Function
    {
        return Ok(js.boolean(false));
    }
    let accept = js.get(step, "accept")?;
    Ok(js.boolean(js.is_undefined(&accept) || js.type_of(&js.get(step, "accept")?) == Type::Function))
}

async fn run<J: Js>(js: J, scope: Scope<J>, state: J::Value, (args, context): (J::Value, J::Value)) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let port = js.call(&hooks, "nestedToolPort", std::slice::from_ref(&context))?;
    if js.is_undefined(&port) {
        let class = js.get(&hooks, "ToolError")?;
        let error = js.call(
            &class,
            "respondToModel",
            &[
                js.string("Mount the fusion grant in experimentalPrograms."),
                js.string("FUSION_GRANT_REQUIRED"),
            ],
        )?;
        return Err(js.throw(error));
    }
    let runner = Runner {
        js,
        port,
        args,
        context,
        values: js.array(&[])?,
        results: js.array(&[])?,
    };
    for step in js.elements(&js.get(&state, "steps")?)? {
        if let Some(failure) = runner.step(&scope, &step).await? {
            return Ok(failure);
        }
    }
    runner.result(true)
}

struct Runner<J: Js> {
    js: J,
    port: J::Value,
    args: J::Value,
    context: J::Value,
    values: J::Value,
    results: J::Value,
}

impl<J: Js> Runner<J> {
    async fn step(&self, scope: &Scope<J>, step: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        js.call(&js.get(&self.context, "signal")?, "throwIfAborted", &[])?;
        let args = match self.arguments(step) {
            Ok(args) => args,
            Err(error) => {
                js.caught(error)?;
                return self
                    .failed(
                        step,
                        js.string("FUSION_ARGUMENTS_FAILED"),
                        js.string("The host could not prepare this step; completed steps were not rolled back."),
                    )
                    .map(Some);
            }
        };
        let result = scope
            .wait_result(js.call(&self.port, "call", &[js.get(step, "tool")?, args]))
            .await?;
        if !js.truthy(&js.get(&result, "ok")?) {
            return self
                .failed(step, js.get(&result, "code")?, js.get(&result, "message")?)
                .map(Some);
        }
        js.call(&self.values, "push", &[js.get(&result, "value")?])?;
        let recorded = js.record(&[("tool", js.get(step, "tool")?), ("value", js.get(&result, "value")?)])?;
        js.call(&self.results, "push", &[recorded])?;
        if !self.accept(step, &result)? {
            return self
                .failed(
                    step,
                    js.string("FUSION_STEP_REJECTED"),
                    js.string("The step did not meet the host success condition."),
                )
                .map(Some);
        }
        Ok(None)
    }

    fn arguments(&self, step: &J::Value) -> JsResult<J> {
        let js = self.js;
        let prepare = js.get(step, "arguments")?;
        let values = js.call(&js.global_value("Array")?, "from", std::slice::from_ref(&self.values))?;
        synchronous(
            js,
            js.invoke(&prepare, step, &[self.args.clone(), freeze(js, values)?])?,
        )
    }

    fn accept(&self, step: &J::Value, result: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let check = || {
            if js.is_undefined(&js.get(step, "accept")?) {
                return Ok(true);
            }
            let accept = js.call(step, "accept", &[js.get(result, "value")?])?;
            Ok(js.equal(&synchronous(js, accept)?, &js.boolean(true)))
        };
        match check() {
            Ok(accepted) => Ok(accepted),
            Err(error) => {
                js.caught(error)?;
                Ok(false)
            }
        }
    }

    fn result(&self, success: bool) -> JsResult<J> {
        let js = self.js;
        js.record(&[
            ("ok", js.boolean(success)),
            ("completedSteps", js.get(&self.values, "length")?),
            ("results", self.results.clone()),
        ])
    }

    fn failed(&self, step: &J::Value, code: J::Value, message: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = self.result(false)?;
        js.set(&result, "failedTool", &js.get(step, "tool")?)?;
        js.set(&result, "error", &js.record(&[("code", code), ("message", message)])?)?;
        Ok(result)
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn synchronous<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if matches!(js.type_of(&value), Type::Object | Type::Function)
        && js.type_of(&js.get(&value, "then")?) == Type::Function
    {
        let pending = js.call(&js.global_value("Promise")?, "resolve", &[value])?;
        js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        return Err(js.error(
            "TypeError",
            "fusion arguments/accept callbacks must return synchronously",
        ));
    }
    Ok(value)
}
