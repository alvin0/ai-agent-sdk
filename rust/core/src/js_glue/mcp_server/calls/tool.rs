use super::{Call, Js, JsResult, Scope, error_result, support};
use crate::js_json_utf16::{decode_with, encode};
use serde_json::Value;
use std::slice::from_ref;

impl<J: Js> Call<J> {
    pub(super) async fn tool(&self, scope: &Scope<J>, name: J::Value) -> JsResult<J> {
        let js = self.js;
        let bytes = support::bytes(js, self.args.clone())?;
        let catalog = js.get(&self.options, "tools")?;
        let result = self.call_tool(scope, (name.clone(), catalog, bytes)).await;
        let result = result.and_then(|decision| self.complete_tool(decision));
        match result {
            Ok(value) => Ok(value),
            Err(error) => self.tool_failure(scope, name, error).await,
        }
    }

    fn complete_tool(&self, decision: J::Value) -> JsResult<J> {
        let js = self.js;
        let failure = js.get(&decision, "failure")?;
        if js.is_undefined(&failure) {
            self.terminal("success", &[])?;
        } else {
            self.terminal("fail", &[js.get(&decision, "failure")?])?;
        }
        js.get(&decision, "result")
    }

    async fn call_tool(&self, scope: &Scope<J>, (name, catalog, bytes): (J::Value, J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let input_limit = js.get(&self.limits, "maxInputBytes")?;
        let output_limit = js.get(&self.limits, "maxOutputBytes")?;
        // No JSON configuration round trip. The server's resolved limits are
        // positive safe integers. Keep any non-scalar failure name in the
        // UTF-16 transport representation.
        let name_json = if js.is_undefined(&catalog) {
            packet(js, name.clone())?
        } else {
            Value::Null
        };
        let result = match crate::mcp::admit_js_tool(
            js.numeric(&bytes).unwrap_or_default(),
            js.numeric(&input_limit).unwrap_or_default(),
            js.is_undefined(&catalog).then_some(&name_json),
        ) {
            Ok(()) => {
                let tool = Tool {
                    call: self,
                    name,
                    catalog,
                };
                tool.execute(scope, output_limit).await?
            }
            Err(response) => response,
        };
        let encoded = serde_json::to_string(&result).map_err(|error| js.error("Error", &error.to_string()))?;
        js.parse(js.string(&decode_with(encoded, false)))
    }

    async fn tool_failure(&self, scope: &Scope<J>, name: J::Value, error: J::Error) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        let code = js.call(&self.hooks, "integrationErrorCode", from_ref(&error))?;
        self.terminal("fail", &[code])?;
        self.report(scope, ("tool", name, error.clone())).await?;
        let message = support::error_message(js, &self.options, error, "tool operation failed")?;
        error_result(js, message, "TOOL_OPERATION_FAILED")
    }
}

pub(super) fn packet<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    let input = js.text(&js.stringify(value)?).unwrap_or_default();
    serde_json::from_str(&encode(&input)).map_err(|error| js.error("Error", &error.to_string()))
}

struct Tool<'a, J: Js> {
    call: &'a Call<J>,
    name: J::Value,
    catalog: J::Value,
}

impl<J: Js> Tool<'_, J> {
    async fn execute(self, scope: &Scope<J>, limit: J::Value) -> JsResult<J, Value> {
        let js = self.call.js;
        let context = &self.call.context;
        let limits = &self.call.limits;
        let parent = js.get(&js.get(context, "mcpReq")?, "signal")?;
        let deadline = super::OperationScope::open(js, parent, js.get(limits, "operationTimeoutMs")?)?;
        let result = self.run(scope, &deadline.signal, limits).await;
        deadline.dispose(js)?;
        self.render(result?, limit)
    }

    async fn run(&self, scope: &Scope<J>, signal: &J::Value, limits: &J::Value) -> JsResult<J> {
        let js = self.call.js;
        js.call(signal, "throwIfAborted", &[])?;
        let hooks = self.call.hooks.clone();
        let id = js.get(&js.get(&self.call.context, "mcpReq")?, "id")?;
        let id = js.global_call("String", &[id])?;
        let id = js.call(&js.string("mcp:"), "concat", &[id])?;
        let call = js.record(&[
            ("callId", js.call(&hooks, "ToolCallId", &[id])?),
            ("toolName", self.name.clone()),
            (
                "rawArguments",
                js.call(&js.global_value("JSON")?, "stringify", from_ref(&self.call.args))?,
            ),
        ])?;
        // The prepared hook keeps the live catalog and policy references.
        // Only materialize a full dispatch request on older runtimes.
        let prepared = js.get_static(&hooks, "dispatchPrepared")?;
        if !js.is_undefined(&prepared) {
            return scope
                .wait_result(js.invoke(
                    &prepared,
                    &hooks,
                    &[
                        self.catalog.clone(),
                        call,
                        signal.clone(),
                        limits.clone(),
                        self.call.options.clone(),
                        js.number(1.0),
                        js.number(1.0),
                    ],
                ))
                .await;
        }
        let request = js.record(&[
            ("catalog", self.catalog.clone()),
            ("call", call),
            (
                "position",
                js.record(&[("turn", js.number(1.0)), ("step", js.number(1.0))])?,
            ),
            ("signal", signal.clone()),
            ("defaultTimeoutMs", js.get(limits, "operationTimeoutMs")?),
            ("teardownTimeoutMs", js.get(limits, "teardownTimeoutMs")?),
        ])?;
        let options = self.call.options.clone();
        for key in ["approvals", "interceptors"] {
            if !js.is_undefined(&js.get(&options, key)?) {
                js.define(&request, key, &js.get(&options, key)?)?;
            }
        }
        scope.wait_result(js.call(&hooks, "dispatchToolCall", &[request])).await
    }

    fn render(&self, result: J::Value, limit: J::Value) -> JsResult<J, Value> {
        let js = self.call.js;
        let bytes = support::bytes(js, result.clone())?;
        let limit = js.numeric(&limit).unwrap_or_default();
        if js.numeric(&bytes).unwrap_or_default() > limit {
            return Ok(crate::mcp::output_too_large(limit));
        }
        let array = js.global_value("Array")?;
        let content = js.call(&array, "from", &[js.get(&result, "content")?])?;
        let extra = js.get(&result, "additionalContext")?;
        let mut blocks = js.elements(&content)?;
        if !js.nullish(&extra) {
            blocks.extend(js.elements(&js.call(&array, "from", &[extra])?)?);
        }
        let hooks = self.call.hooks.clone();
        let content = blocks
            .into_iter()
            .map(|block| {
                let valid = js.call(&hooks, "isJsonValue", from_ref(&block))?;
                if js.truthy(&valid) {
                    Ok(block)
                } else {
                    js.record(&[("type", js.get(&block, "type")?)])
                }
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        let tool = js.record(&[
            ("content", js.array(&content)?),
            ("isError", js.get(&result, "isError")?),
        ])?;
        let key = if js.truthy(&js.get(&result, "isError")?) {
            "error"
        } else {
            "value"
        };
        js.define(&tool, key, &js.get(&result, key)?)?;
        Ok(crate::mcp::finish_js_tool(&packet(js, tool)?))
    }
}
