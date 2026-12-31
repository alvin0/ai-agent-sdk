use super::{Js, JsResult, overlay};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    promise::{Scope, promise},
};
use crate::run_engine::program::sdk::fusion;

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
    let names = named(js, &steps)?;
    let plan = fusion::Plan::capture(names.into_iter().map(|(name, _)| name), |a, b| js.equal(a, b));
    let allow = freeze(js, js.array(&plan.allow)?)?;
    let grant = freeze(
        js,
        js.record(&[
            ("tool", js.get(options, "name")?),
            ("allow", allow),
            ("maxCalls", js.number(f64::from(plan.maximum))),
        ])?,
    )?;
    freeze(js, js.record(&[("tool", tool), ("grant", grant)])?)
}

type NamedSteps<V> = Vec<(V, V)>;

fn named<J: Js>(js: J, steps: &J::Value) -> JsResult<J, NamedSteps<J::Value>> {
    js.elements(steps)?
        .into_iter()
        .map(|step| Ok((js.get(&step, "tool")?, step)))
        .collect()
}

fn capture<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let steps = js.get(options, "steps")?;
    let length = || -> JsResult<J, Option<f64>> { Ok(js.numeric(&js.get(&js.get(options, "steps")?, "length")?)) };
    if !fusion::check_size(js.is_array(&steps)?, length)? {
        return Err(js.error("RangeError", fusion::SIZE));
    }
    let map = js.function(move |[step, _, _]| {
        if js.type_of(&step) != Type::Object {
            return Err(js.error("TypeError", fusion::DENSE));
        }
        freeze(js, overlay(js, step, &[])?)
    })?;
    let steps = js.call(&js.global_value("Array")?, "from", &[js.get(options, "steps")?, map])?;
    let check = bind_callback(js, options, move |[options, step, _]| valid_step(js, &options, &step))?;
    if !js.truthy(&js.call(&steps, "every", &[check])?) {
        return Err(js.error("TypeError", fusion::DEFINITION));
    }
    Ok(steps)
}

fn valid_step<J: Js>(js: J, options: &J::Value, step: &J::Value) -> JsResult<J> {
    let name = js.get(step, "tool")?;
    let valid = fusion::check_step::<J::Error>(
        js.type_of(&name) == Type::String,
        || Ok(js.truthy(&js.call(&name, "trim", &[])?)),
        || Ok(js.equal(&js.get(step, "tool")?, &js.get(options, "name")?)),
        |callback| match callback {
            fusion::Callback::Arguments => Ok(js.type_of(&js.get(step, "arguments")?) == Type::Function),
            fusion::Callback::Accept => {
                Ok(js.is_undefined(&js.get(step, "accept")?) || js.type_of(&js.get(step, "accept")?) == Type::Function)
            }
        },
    )?;
    Ok(js.boolean(valid))
}

async fn run<J: Js>(js: J, scope: Scope<J>, state: J::Value, (args, context): (J::Value, J::Value)) -> JsResult<J> {
    let hooks = js.get(&state, "hooks")?;
    let port = js.call(&hooks, "nestedToolPort", std::slice::from_ref(&context))?;
    if js.is_undefined(&port) {
        let failure = fusion::grant_required();
        let class = js.get(&hooks, "ToolError")?;
        let error = js.call(
            &class,
            "respondToModel",
            &[js.string(&failure.message), js.string(&failure.code)],
        )?;
        return Err(js.throw(error));
    }
    let mut runner = Runner {
        js,
        scope,
        port,
        args,
        context,
    };
    let steps = named(js, &js.get(&state, "steps")?)?;
    let report = fusion::run(steps, &mut runner).await?;
    deliver(js, report)
}

fn deliver<J: Js>(js: J, report: fusion::Report<J::Value, J::Value>) -> JsResult<J> {
    let mut rows = Vec::with_capacity(report.results.len());
    for row in report.results {
        rows.push(js.record(&[("tool", row.tool), ("value", row.value)])?);
    }
    let result = js.record(&[
        ("ok", js.boolean(report.ok)),
        ("completedSteps", js.number(f64::from(report.completed_steps))),
        ("results", js.array(&rows)?),
    ])?;
    if let Some((tool, error)) = report.failed_tool.zip(report.error) {
        js.set(&result, "failedTool", &tool)?;
        let failure = js.record(&[("code", error.code), ("message", error.message)])?;
        js.set(&result, "error", &failure)?;
    }
    Ok(result)
}

struct Runner<J: Js> {
    js: J,
    scope: Scope<J>,
    port: J::Value,
    args: J::Value,
    context: J::Value,
}

impl<J: Js> fusion::Effects<J::Value, J::Value> for Runner<J> {
    type Value = J::Value;
    type Error = J::Error;
    fn text(&self, text: &'static str) -> J::Value {
        self.js.string(text)
    }
    fn before(&self) -> JsResult<J, ()> {
        let js = self.js;
        js.call(&js.get(&self.context, "signal")?, "throwIfAborted", &[])
            .map(drop)
    }
    fn arguments(&self, step: &J::Value, values: &[J::Value]) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let prepare = || {
            let callback = js.get(step, "arguments")?;
            let prior = freeze(js, js.array(values)?)?;
            synchronous(js, js.invoke(&callback, step, &[self.args.clone(), prior])?)
        };
        match prepare() {
            Ok(value) => Ok(Some(value)),
            Err(error) => {
                js.caught(error)?;
                Ok(None)
            }
        }
    }
    async fn call(
        &mut self,
        name: &J::Value,
        args: J::Value,
    ) -> JsResult<J, Result<J::Value, fusion::Failure<J::Value>>> {
        let js = self.js;
        let result = self
            .scope
            .wait_result(js.call(&self.port, "call", &[name.clone(), args]))
            .await?;
        if js.truthy(&js.get(&result, "ok")?) {
            return Ok(Ok(js.get(&result, "value")?));
        }
        Ok(Err(fusion::Failure {
            code: js.get(&result, "code")?,
            message: js.get(&result, "message")?,
        }))
    }
    fn accept(&self, step: &J::Value, value: &J::Value) -> JsResult<J, Option<bool>> {
        let js = self.js;
        let check = || {
            if js.is_undefined(&js.get(step, "accept")?) {
                return Ok(None);
            }
            let accepted = js.call(step, "accept", std::slice::from_ref(value))?;
            Ok(Some(js.equal(&synchronous(js, accepted)?, &js.boolean(true))))
        };
        match check() {
            Ok(accepted) => Ok(accepted),
            Err(error) => {
                js.caught(error)?;
                Ok(Some(false))
            }
        }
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
