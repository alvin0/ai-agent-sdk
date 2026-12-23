use super::{Hooks, Js, JsResult, decision, is};
use crate::js_glue::promise::{Scope, promise};

impl<J: Js> Hooks<J> {
    pub(super) fn interceptor(&self, approver: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = js.record_static(&[("duration", js.new_instance("WeakMap", &[])?), ("approver", approver)])?;
        let interceptor = js.record_static(&[("name", js.string("lifecycle-hooks"))])?;
        for name in ["rewritesArguments", "before", "permission", "denied", "around", "after"] {
            let method = self.method(&state, move |hooks, state, args| hooks.tool_method(name, state, args))?;
            js.define(&interceptor, name, &method)?;
        }
        Ok(interceptor)
    }

    fn tool_method(&self, name: &'static str, state: J::Value, args: [J::Value; 3]) -> JsResult<J> {
        if name == "rewritesArguments" {
            let [call, _, _] = args;
            return self.rewrites_arguments(&call);
        }
        let hooks = self.clone();
        promise(
            self.js,
            |job| async move { hooks.tool(&job, name, (state, args)).await },
        )
    }

    fn rewrites_arguments(&self, call: &J::Value) -> JsResult<J> {
        let js = self.js;
        let registry = js.get_static(&self.scope, "registry")?;
        for name in ["PreToolUse", "PermissionRequest"] {
            if js.truthy(&js.call_static(
                &registry,
                "matchesTool",
                &[js.string(name), js.get_static(call, "toolName")?],
            )?) {
                return Ok(js.boolean(true));
            }
        }
        Ok(js.boolean(false))
    }

    async fn tool(
        &self,
        job: &Scope<J>,
        operation: &str,
        (settings, [call, second, third]): (J::Value, [J::Value; 3]),
    ) -> JsResult<J> {
        let js = self.js;
        if operation == "around" {
            return self.around(job, &settings, (call, second)).await;
        }
        if operation == "denied" {
            let payload = identity(js, &call)?;
            js.define(&payload, "reason", &second)?;
            js.define(&payload, "by", &third)?;
            job.wait_result(self.fire(
                "PermissionDenied",
                payload,
                (js.get_static(&call, "signal")?, js.undefined()),
            ))
            .await?;
            self.assert_running()?;
            return Ok(js.undefined());
        }
        let state = js.record_static(&[
            ("call", call),
            ("second", second),
            ("third", third),
            ("settings", settings),
        ])?;
        let (name, fields, input) = self.tool_plan(operation, &state)?;
        let effects = self.effects(state.clone(), fields, Self::tool_effect)?;
        self.tool_callbacks(&effects.methods, operation)?;
        let projected = job.wait_result(self.task(name, input, effects)).await?;
        self.tool_output(operation, &state, projected)
    }

    fn tool_plan(
        &self,
        name: &str,
        state: &J::Value,
    ) -> JsResult<J, (&'static str, &'static [&'static str], J::Value)> {
        let js = self.js;
        Ok(match name {
            "before" => (
                "hookAdapterToolPre",
                &["pre", "assert", "replace", "next"],
                js.object()?,
            ),
            "permission" => (
                "hookAdapterToolPermission",
                &["permission", "assert", "pending"],
                js.record_static(&[(
                    "approver",
                    js.get_static(&js.get_static(state, "settings")?, "approver")?,
                )])?,
            ),
            _ => (
                "hookAdapterToolPost",
                &["postNext", "failed", "post", "assert"],
                js.record_static(&[(
                    "failed",
                    js.boolean(js.equal(
                        &js.get_static(&js.get_static(state, "second")?, "isError")?,
                        &js.boolean(true),
                    )),
                )])?,
            ),
        })
    }

    fn tool_output(&self, name: &str, state: &J::Value, projected: J::Value) -> JsResult<J> {
        let js = self.js;
        if name == "permission" {
            return super::overlay(js, js.get_static(state, "answer")?, &[("by", js.string("hook"))]);
        }
        if name == "after" && is(js, &projected, "kind", "replace")? {
            return js.record_static(&[
                ("kind", js.string("replace")),
                ("content", js.get_static(state, "replacement")?),
            ]);
        }
        if js.nullish(&projected) {
            js.get_static(state, "inner")
        } else {
            Ok(projected)
        }
    }

    async fn around(&self, job: &Scope<J>, settings: &J::Value, (call, next): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        self.assert_running()?;
        let clock = js.global_value("performance")?;
        let now = || -> JsResult<J, f64> { Ok(js.numeric(&js.call_static(&clock, "now", &[])?).unwrap_or(f64::NAN)) };
        let start = now()?;
        let result = match js.invoke(&next, &js.undefined(), &[]) {
            Ok(value) => job.wait_result(Ok(value)).await,
            Err(error) => Err(error),
        };
        js.call_static(
            &js.get_static(settings, "duration")?,
            "set",
            &[call, js.number(now()? - start)],
        )?;
        result
    }

    fn tool_effect(&self, state: J::Value, name: &'static str, _: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "assert" => self.assert_running(),
            "replace" => js.opt_call(
                &js.get_static(&state, "call")?,
                "replaceArgs",
                &[js.get_static(&state, "updatedArgs")?],
            ),
            _ => {
                let hooks = self.clone();
                promise(
                    js,
                    |job| async move { hooks.async_tool_effect(&job, &state, name).await },
                )
            }
        }
    }

    async fn async_tool_effect(&self, job: &Scope<J>, state: &J::Value, name: &str) -> JsResult<J> {
        let js = self.js;
        if matches!(name, "next" | "postNext") {
            let next = js.get(state, if name == "next" { "second" } else { "third" })?;
            let inner = job.wait_result(js.invoke(&next, &js.undefined(), &[])).await?;
            js.set_static(state, "inner", &inner)?;
            return js.get_static(&inner, "kind");
        }
        let call = js.get_static(state, "call")?;
        match name {
            "pre" => self.pre(job, state, &call).await,
            "permission" | "pending" => self.permission(job, state, (&call, name == "pending")).await,
            _ => self.post(job, state, (&call, name == "failed")).await,
        }
    }

    async fn pre(&self, job: &Scope<J>, state: &J::Value, call: &J::Value) -> JsResult<J> {
        let js = self.js;
        let payload = identity(js, call)?;
        js.define(&payload, "rawArguments", &js.get_static(call, "rawArguments")?)?;
        let signal = js.get_static(call, "signal")?;
        let position = js.record_static(&[
            ("turn", js.get_static(call, "turn")?),
            ("step", js.get_static(call, "step")?),
        ])?;
        let output = job
            .wait_result(self.fire("PreToolUse", payload, (signal, position)))
            .await?;
        let projected = decision(js, &output)?;
        let updated = js.get_static(&output, "updatedArgs")?;
        js.set_static(state, "updatedArgs", &updated)?;
        js.set_static(&projected, "updated", &js.boolean(!js.is_undefined(&updated)))?;
        Ok(projected)
    }

    async fn permission(&self, job: &Scope<J>, state: &J::Value, (call, pending): (&J::Value, bool)) -> JsResult<J> {
        let js = self.js;
        if pending {
            let message = js.call_static(
                &js.string("Awaiting approval for "),
                "concat",
                &[js.get_static(call, "toolName")?],
            )?;
            let payload = js.record_static(&[
                ("notificationType", js.string("approval-pending")),
                ("message", message),
            ])?;
            job.wait_result(self.fire(
                "Notification",
                payload,
                (js.get_static(call, "signal")?, js.undefined()),
            ))
            .await?;
            return Ok(js.undefined());
        }
        let payload = identity(js, call)?;
        set_defined(js, &payload, "reason", js.get_static(state, "second")?)?;
        let answer = job
            .wait_result(self.fire(
                "PermissionRequest",
                payload,
                (js.get_static(call, "signal")?, js.undefined()),
            ))
            .await?;
        js.set_static(state, "answer", &answer)?;
        js.get_static(&answer, "decision")
    }

    async fn post(&self, job: &Scope<J>, state: &J::Value, (call, failed): (&J::Value, bool)) -> JsResult<J> {
        let js = self.js;
        let result = js.get_static(state, "second")?;
        if failed && !js.truthy(&js.get_static(&result, "isError")?) {
            return Ok(js.undefined());
        }
        let durations = js.get_static(&js.get_static(state, "settings")?, "duration")?;
        let duration = js.call_static(&durations, "get", std::slice::from_ref(call))?;
        let payload = identity(js, call)?;
        js.define(&payload, "result", &result)?;
        set_defined(js, &payload, "durationMs", duration)?;
        let name = if failed {
            js.define(&payload, "error", &js.get_static(&result, "error")?)?;
            "PostToolUseFailure"
        } else {
            "PostToolUse"
        };
        let output = job
            .wait_result(self.fire(name, payload, (js.get_static(call, "signal")?, js.undefined())))
            .await?;
        if failed {
            return Ok(js.undefined());
        }
        let replacement = js.get_static(&output, "updatedResult")?;
        js.set_static(state, "replacement", &replacement)?;
        let projected = decision(js, &output)?;
        js.set_static(&projected, "replacement", &js.boolean(!js.is_undefined(&replacement)))?;
        Ok(projected)
    }

    fn tool_callbacks(&self, effects: &J::Value, operation: &str) -> JsResult<J, ()> {
        let js = self.js;
        let aliases = match operation {
            "before" => &[("emit", "pre")][..],
            "permission" => &[("emit", "permission")],
            _ => &[("emit", "post"), ("next", "postNext")],
        };
        for (name, target) in aliases {
            js.set(effects, name, &js.get(effects, target)?)?;
        }
        Ok(())
    }
}

fn identity<J: Js>(js: J, call: &J::Value) -> JsResult<J> {
    let value = js.record_static(&[
        ("toolCallId", js.get_static(call, "callId")?),
        ("toolName", js.get_static(call, "toolName")?),
        ("args", js.get_static(call, "args")?),
    ])?;
    if !js.is_undefined(&js.get_static(call, "parentCallId")?) {
        js.define(&value, "parentCallId", &js.get_static(call, "parentCallId")?)?;
    }
    Ok(value)
}

fn set_defined<J: Js>(js: J, output: &J::Value, key: &str, value: J::Value) -> JsResult<J, ()> {
    if !js.is_undefined(&value) {
        js.define(output, key, &value)?;
    }
    Ok(())
}
