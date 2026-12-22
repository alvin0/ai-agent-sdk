use super::{Js, JsResult, Pipeline, overlay};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    promise::{Scope, promise},
};

impl<J: Js> Pipeline<J> {
    pub(super) fn execute_tool(&self, call: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        promise(js, |scope| async move {
            let pipeline = Self { js, hooks };
            let body = Body::new(&pipeline, call, signal)?;
            body.run(&scope).await
        })
    }
}

struct Body<'a, J: Js> {
    pipeline: &'a Pipeline<J>,
    call: J::Value,
    signal: J::Value,
    context: J::Value,
    tool: J::Value,
    extra_context: J::Value,
    conclusion: J::Value,
    run_context: J::Value,
}

impl<'a, J: Js> Body<'a, J> {
    fn new(pipeline: &'a Pipeline<J>, call: J::Value, signal: J::Value) -> JsResult<J, Self> {
        let js = pipeline.js;
        let context = js.get(&call, "context")?;
        let tool = js.get(&call, "tool")?;
        let extra_context = js.array(&[])?;
        let conclusion = js.object()?;
        let conclude = bind_callback(js, &conclusion, move |[state, _, _]| {
            js.set(&state, "done", &js.boolean(true))?;
            Ok(js.undefined())
        })?;
        let add_context = bind_callback(js, &extra_context, move |[extra, value, _]| {
            if js.type_of(&value) == Type::String {
                js.call(
                    &extra,
                    "push",
                    &[js.record(&[("type", js.string("text")), ("text", value)])?],
                )?;
            } else {
                let values = js.call(&js.global_value("Array")?, "from", &[value])?;
                js.call(&extra, "push", &js.elements(&values)?)?;
            }
            Ok(js.undefined())
        })?;
        let options = js.get(&call, "options")?;
        let run_context = overlay(js, js.get(&options, "position")?, &[])?;
        for key in ["turn", "step", "callId", "toolName"] {
            js.set(&run_context, key, &js.get(&context, key)?)?;
        }
        js.set(&run_context, "signal", &signal)?;
        pipeline.copy_if_defined(&run_context, &context, "logger")?;
        js.set(&run_context, "concludeTurn", &conclude)?;
        js.set(&run_context, "addContext", &add_context)?;
        pipeline.hook("bindChildWaits", &[js.get(&options, "call")?, run_context.clone()])?;
        pipeline.hook("bindNestedToolPort", &[call.clone(), run_context.clone()])?;
        Ok(Self {
            pipeline,
            call,
            signal,
            context,
            tool,
            extra_context,
            conclusion,
            run_context,
        })
    }

    async fn run(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.pipeline.js;
        let resume = if js.truthy(&js.get(&self.tool, "awaitsPerson")?)
            && !js.equal(
                &js.get(&self.tool, "name")?,
                &js.get(&self.pipeline.hooks, "requestUserInputName")?,
            ) {
            self.pipeline
                .hook("startChildWait", std::slice::from_ref(&self.run_context))?
        } else {
            js.undefined()
        };
        let result = match self.call_tool(scope).await {
            Ok(value) => Ok(Ok(value)),
            Err(error) => self.failure(js.caught(error)?).map(Err),
        }
        .map_err(|error| js.caught(error));
        if !js.nullish(&resume) {
            js.invoke(&resume, &js.undefined(), &[])?;
        }
        let value = match result {
            Ok(Ok(value)) => value,
            Ok(Err(failure)) => return Ok(failure),
            Err(error) => return Err(js.throw(error?)),
        };
        if !js.is_undefined(&value) && !js.truthy(&self.pipeline.hook("isJsonValue", std::slice::from_ref(&value))?) {
            return self.pipeline.failure(
                self.pipeline.concat(
                    "tool \"",
                    js.get(&self.tool, "name")?,
                    concat!(
                        "\" returned a value that is not lossless JSON; ",
                        "return plain objects, arrays, strings, finite numbers, booleans, or null"
                    ),
                )?,
                "INVALID_TOOL_RESULT",
            );
        }
        self.result(value)
    }

    async fn call_tool(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.pipeline.js;
        let data = js.record(&[
            ("tool", self.tool.clone()),
            ("context", self.context.clone()),
            ("runContext", self.run_context.clone()),
        ])?;
        let invoke = bind_callback(js, &data, move |[data, _, _]| {
            let tool = js.get(&data, "tool")?;
            let execute = js.get(&tool, "execute")?;
            js.invoke(
                &execute,
                &tool,
                &[
                    js.get(&js.get(&data, "context")?, "args")?,
                    js.get(&data, "runContext")?,
                ],
            )
        })?;
        scope
            .wait_result(self.pipeline.hook("toolCallback", &[js.string("execute"), invoke]))
            .await
    }

    fn failure(&self, error: J::Value) -> JsResult<J> {
        let js = self.pipeline.js;
        let class = js.get(&self.pipeline.hooks, "ToolError")?;
        let is_tool = js.is_instance(&error, &class)?;
        if is_tool && js.equal(&js.get(&error, "disposition")?, &js.string("fatal")) {
            return Err(js.throw(error));
        }
        if self.pipeline.aborted(&self.signal)? && !is_tool {
            return self
                .pipeline
                .failure(js.string("the call was cancelled"), "TOOL_ABORTED");
        }
        let reason = self.pipeline.hook(
            "publicToolException",
            &[
                error.clone(),
                js.get(&js.get(&self.call, "options")?, "publicErrorsOnly")?,
            ],
        )?;
        let message = super::support::message(js, &reason)?;
        let code = if is_tool {
            js.get(&error, "code")?
        } else {
            js.string("TOOL_FAILED")
        };
        let extra = js.object()?;
        self.attach_context(&extra)?;
        self.pipeline.build_failure(message, code, &extra)
    }

    fn result(&self, value: J::Value) -> JsResult<J> {
        let js = self.pipeline.js;
        let retained = if js.truthy(&js.get(&self.tool, "omitResultValue")?) {
            js.undefined()
        } else {
            value.clone()
        };
        let rendered = self.render(value);
        let (content, meta) = match rendered {
            Ok(pair) => pair,
            Err(error) => {
                let error = js.caught(error)?;
                let content = self.pipeline.hook("renderJsonValue", std::slice::from_ref(&retained))?;
                let meta = js.record(&[("renderError", super::support::message(js, &error)?)])?;
                (content, meta)
            }
        };
        let result = js.record(&[
            ("isError", js.boolean(false)),
            ("value", retained),
            ("content", content),
        ])?;
        if !js.is_undefined(&meta) {
            js.define(&result, "meta", &meta)?;
        }
        self.attach_context(&result)?;
        if js.truthy(&js.get(&self.conclusion, "done")?) {
            js.define(&result, "concludesTurn", &js.boolean(true))?;
        }
        Ok(result)
    }

    fn render(&self, value: J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.pipeline.js;
        let content = if js.is_undefined(&js.get(&self.tool, "render")?) {
            self.pipeline.hook("renderJsonValue", std::slice::from_ref(&value))?
        } else {
            let render = js.get(&self.tool, "render")?;
            js.invoke(&render, &self.tool, &[value.clone(), js.get(&self.context, "args")?])?
        };
        let meta = js.get(&self.tool, "meta")?;
        let meta = if js.nullish(&meta) {
            js.undefined()
        } else {
            js.invoke(&meta, &self.tool, &[value, js.get(&self.context, "args")?])?
        };
        Ok((content, meta))
    }

    fn attach_context(&self, result: &J::Value) -> JsResult<J, ()> {
        let js = self.pipeline.js;
        if js.truthy(&js.get(&self.extra_context, "length")?) {
            js.set(result, "additionalContext", &self.extra_context)?;
        }
        Ok(())
    }
}
