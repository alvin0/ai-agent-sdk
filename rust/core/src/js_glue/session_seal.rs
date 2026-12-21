//! Independent terminal claim for external composition owners.
use super::{Js, JsResult, promise::promise, session::policy};
use serde_json::Value;

fn invoke<J: Js>(js: J, hooks: &J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, key)?, &js.undefined(), args)
}

fn coded_error<J: Js>(js: J, message: J::Value, code: J::Value) -> JsResult<J> {
    let error = js.new_instance("Error", &[message])?;
    if !js.is_undefined(&code) {
        js.set_static(&error, "code", &code)?;
    }
    Ok(error)
}
fn field<'a>(payload: &'a Value, key: &str) -> &'a str {
    payload.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn sealed_error<J: Js>(js: J, hooks: &J::Value, report: &J::Value, failure: J::Value) -> JsResult<J> {
    js.construct(
        &js.get(hooks, "AgentRunError")?,
        &[
            js.string("Agent run did not complete"),
            js.get(&failure, "code")?,
            report.clone(),
            js.record(&[("cause", failure)])?,
        ],
    )
}

pub(in crate::js_glue) fn seal<J: Js>(js: J, input: &J::Value, hooks: &J::Value) -> JsResult<J> {
    policy(js, "sessionSealRun", &Value::Null, |step, payload| {
        match step {
            "seal" => {
                return Ok(Value::Bool(js.truthy(&js.call(
                    &js.get(input, "terminal")?,
                    "seal",
                    &[],
                )?)));
            }
            "abort" => {
                js.call(input, "abort", &[])?;
            }
            "tools" => {
                let tools = js.get(input, "toolSources")?;
                js.call(&tools, "resolve", &[js.call(input, "currentToolSources", &[])?])?;
            }
            "finalize" => {
                let code = js.string(field(&payload, "code"));
                let failure = coded_error(js, js.string(field(&payload, "message")), code.clone())?;
                Seal {
                    js,
                    input: input.clone(),
                    hooks: hooks.clone(),
                }
                .finalize(js.string(field(&payload, "status")), failure)?;
            }
            _ => return Err(js.error("Error", "Unknown session seal effect")),
        }
        Ok(Value::Null)
    })?;
    js.get(&js.get(input, "report")?, "promise")
}

struct Seal<J: Js> {
    js: J,
    input: J::Value,
    hooks: J::Value,
}

impl<J: Js> Seal<J> {
    fn finalize(self, status: J::Value, failure: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let ledger = js.get(&self.input, "ledger")?;
        let pending = js.call(&ledger, "finalize", &[status, js.boolean(false), failure.clone()])?;
        let release = js.get(&self.input, "release")?;
        let done = promise(js, |scope| async move {
            let result = match scope.wait_result(Ok(pending)).await {
                Ok(legacy) => self.publish(legacy, failure),
                Err(error) => Err(error),
            };
            if let Err(error) = result {
                let error = js.caught(error)?;
                self.reject(&error)?;
            }
            Ok(js.undefined())
        })?;
        js.call(&done, "finally", &[release])?;
        Ok(())
    }

    fn reject(&self, error: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&js.get(&self.input, "report")?, "reject", std::slice::from_ref(error))?;
        js.call(&js.get(&self.input, "result")?, "reject", std::slice::from_ref(error))?;
        js.call(&js.get(&self.input, "buffer")?, "fail", std::slice::from_ref(error))
    }

    fn publish(&self, legacy: J::Value, failure: J::Value) -> JsResult<J> {
        let js = self.js;
        let record = invoke(
            js,
            &self.hooks,
            "createRunTerminalRecord",
            std::slice::from_ref(&legacy),
        )?;
        let report = invoke(
            js,
            &self.hooks,
            "withTerminalDelivery",
            &[record, js.get(&legacy, "delivery")?],
        )?;
        let error = sealed_error(js, &self.hooks, &report, failure)?;
        js.call(&js.get(&self.input, "report")?, "resolve", &[report])?;
        js.call(&js.get(&self.input, "result")?, "reject", std::slice::from_ref(&error))?;
        js.call(&js.get(&self.input, "buffer")?, "fail", &[error])
    }
}
