use super::{Js, JsResult, Pipeline, overlay};
use crate::js_glue::promise::Scope;

impl<J: Js> Pipeline<J> {
    pub(super) async fn authorize(&self, scope: &Scope<J>, prepared: J::Value) -> JsResult<J> {
        let js = self.js;
        let failure = js.get(&prepared, "argumentFailure")?;
        if !js.is_undefined(&failure) {
            return self.final_result(failure);
        }
        let authorization = super::authorization::Authorization::new(self, &prepared)?;
        let final_result = authorization.evaluate(scope, &prepared).await?;
        if !js.is_undefined(&final_result) {
            return Ok(final_result);
        }
        let context = authorization.context()?;
        let prepared = overlay(js, prepared, &[("context", context.clone())])?;
        let tool = js.get(&context, "tool")?;
        if js.is_undefined(&tool) {
            return self.final_result(self.unknown(&js.get(&context, "toolName")?)?);
        }
        js.record(&[
            ("kind", js.string("authorized")),
            ("call", overlay(js, prepared, &[("tool", tool)])?),
        ])
    }

    pub(super) fn final_result(&self, result: J::Value) -> JsResult<J> {
        let js = self.js;
        js.record(&[("kind", js.string("final")), ("result", result)])
    }

    pub(super) async fn body(&self, scope: &Scope<J>, call: J::Value, waits: J::Value) -> JsResult<J> {
        let js = self.js;
        let context = js.get(&call, "context")?;
        let tool = js.get(&call, "tool")?;
        if self.aborted(&js.get(&context, "signal")?)? {
            return self.cancelled();
        }
        let invoke = self.body_terminal([&call, &tool, &context], waits)?;
        let around = self.chain(&call, ("around", vec![context.clone()]), invoke)?;
        let executed = scope.wait_result(js.invoke(&around, &js.undefined(), &[])).await?;
        self.failure_metadata(executed, tool, context)
    }

    fn body_terminal(&self, [call, tool, context]: [&J::Value; 3], waits: J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.hooks.clone();
        let run = js.function5(move |[call, tool, context, waits, _]| {
            let pipeline = Self {
                js,
                hooks: hooks.clone(),
            };
            pipeline.execute([&call, &tool, &context], waits)
        })?;
        js.call(
            &run,
            "bind",
            &[js.undefined(), call.clone(), tool.clone(), context.clone(), waits],
        )
    }

    fn execute(&self, [call, tool, context]: [&J::Value; 3], waits: J::Value) -> JsResult<J> {
        let js = self.js;
        let timeout = js.get(tool, "timeoutMs")?;
        let timeout = if js.nullish(&timeout) {
            js.get(&js.get(call, "options")?, "defaultTimeoutMs")?
        } else {
            timeout
        };
        let signal = js.get(context, "signal")?;
        let teardown = js.get(&js.get(call, "options")?, "teardownTimeoutMs")?;
        let teardown = if js.nullish(&teardown) {
            js.number(30_000.0)
        } else {
            teardown
        };
        let hooks = self.hooks.clone();
        let execute = js.function(move |[call, signal, _]| {
            Self {
                js,
                hooks: hooks.clone(),
            }
            .execute_tool(call, signal)
        })?;
        let execute = js.call(&execute, "bind", &[js.undefined(), call.clone()])?;
        self.with_timeout(
            timeout,
            signal,
            (
                execute,
                js.record(&[("teardownTimeoutMs", teardown), ("waits", waits)])?,
            ),
        )
    }

    fn failure_metadata(&self, executed: J::Value, tool: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&js.get(&executed, "isError")?)
            || !js.is_undefined(&js.get(&executed, "meta")?)
            || js.is_undefined(&js.get(&tool, "meta")?)
        {
            return Ok(executed);
        }
        let replacement = (|| {
            let meta = js.call(&tool, "meta", &[js.undefined(), js.get(&context, "args")?])?;
            if js.is_undefined(&meta) {
                return Ok(executed.clone());
            }
            overlay(js, executed.clone(), &[("meta", meta)])
        })();
        match replacement {
            Ok(result) => Ok(result),
            Err(error) => {
                js.caught(error)?;
                Ok(executed)
            }
        }
    }

    pub(super) async fn finalize(&self, scope: &Scope<J>, call: J::Value, executed: J::Value) -> JsResult<J> {
        let js = self.js;
        let accept = js.function(move |_| {
            let verdict = js.record(&[("kind", js.string("accept"))])?;
            js.call(&js.global_value("Promise")?, "resolve", &[verdict])
        })?;
        let after = self.chain(
            &call,
            ("after", vec![js.get(&call, "context")?, executed.clone()]),
            accept,
        )?;
        let verdict = scope.wait_result(js.invoke(&after, &js.undefined(), &[])).await?;
        if self.matches(&verdict, "accept")? {
            return Ok(executed);
        }
        if !self.matches(&verdict, "replace")? {
            return self.blocked(&verdict, false);
        }
        let failed = js.truthy(&js.get(&executed, "isError")?);
        let result = if failed {
            self.blocked(&verdict, true)?
        } else {
            js.record(&[
                ("isError", js.boolean(false)),
                ("value", js.undefined()),
                ("content", js.get(&verdict, "content")?),
            ])?
        };
        self.copy_if_defined(&result, &verdict, "meta")?;
        if !failed && js.equal(&js.get(&executed, "concludesTurn")?, &js.boolean(true)) {
            js.set(&result, "concludesTurn", &js.boolean(true))?;
        }
        Ok(result)
    }

    fn matches(&self, decision: &J::Value, kind: &str) -> JsResult<J, bool> {
        Ok(self
            .js
            .truthy(&self.hook("matchesPostToolDecision", &[decision.clone(), self.js.string(kind)])?))
    }

    fn blocked(&self, verdict: &J::Value, replace: bool) -> JsResult<J> {
        let js = self.js;
        let text = js.function(move |[block, _, _]| {
            if js.equal(&js.get(&block, "type")?, &js.string("text")) {
                js.get(&block, "text")
            } else {
                Ok(js.string(""))
            }
        })?;
        // TS reads once for the diagnostic, then again for the public content.
        let key = if replace { "content" } else { "feedback" };
        let mapped = js.call(&js.get(verdict, key)?, "map", &[text])?;
        let code = if replace {
            js.undefined()
        } else {
            js.get(verdict, "code")?
        };
        let input = js.record(&[("text", mapped), ("code", code), ("replace", js.boolean(replace))])?;
        let failed = self.hook("toolPolicy", &[js.string("policyFailure"), input])?;
        overlay(js, failed, &[("content", js.get(verdict, key)?)])
    }

    fn chain(&self, call: &J::Value, (key, args): (&str, Vec<J::Value>), mut next: J::Value) -> JsResult<J> {
        let js = self.js;
        let interceptors = js.get(&js.get(call, "options")?, "interceptors")?;
        if js.nullish(&interceptors) {
            return Ok(next);
        }
        let length = js.numeric(&js.get(&interceptors, "length")?).unwrap_or_default();
        let mut index = length;
        while index > 0.0 {
            index -= 1.0;
            let receiver = js.get(&interceptors, &index.to_string())?;
            if js.is_undefined(&receiver) {
                continue;
            }
            let hook = js.get(&receiver, key)?;
            if js.nullish(&hook) {
                continue;
            }
            let mut bind = vec![receiver];
            bind.extend(args.iter().cloned());
            let hook = js.call(&hook, "bind", &bind)?;
            let invoke = js.function(move |[hook, inner, _]| js.invoke(&hook, &js.undefined(), &[inner]))?;
            next = js.call(&invoke, "bind", &[js.undefined(), hook, next])?;
        }
        Ok(next)
    }
}
