mod deadline;
mod effect;
pub(super) mod frame;
mod support;
mod tool;

use super::{Js, JsResult, Scope, promise};
use deadline::OperationScope;

pub(super) fn dispatch<J: Js>(js: J, operation: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get(args, "0")?;
    match operation {
        "mcpToolLimits" => support::overrides(js, &options, args, &hooks),
        "mcpToolMissing" => frame::missing(js, options),
        "mcpToolFailed" => frame::failed(js, options, args),
        "mcpServerFamily" => family(js, &options),
        "mcpServerLimits" => support::limits(js, &options, &js.get(&hooks, "MCP_SERVER_DEFAULTS")?),
        "mcpServerBytes" => support::bytes(js, options),
        "mcpServerIdentity" => support::assert_identity(js, options, js.get(args, "1")?),
        "mcpServerOperationScope" => OperationScope::open(js, options, js.get(args, "1")?)?.expose(js),
        "mcpServerRace" => {
            let signal = js.get(args, "1")?;
            let timeout = js.get(args, "2")?;
            let settle = js.get(&hooks, "waitForSettlement")?;
            promise(js, move |scope| async move {
                deadline::race(js, &scope, (options, &signal), (settle, timeout)).await
            })
        }
        "mcpCallSession" | "mcpCallRuntimeAgent" | "mcpCallTool" => {
            let target = js.get(args, "1")?;
            let input = js.get(args, "2")?;
            let context = js.get(args, "3")?;
            let kind = match operation {
                "mcpCallTool" => CallKind::Tool,
                "mcpCallSession" => CallKind::Session,
                _ => CallKind::Runtime,
            };
            promise(js, |scope| {
                run(js, scope, ([options, target, input, context], hooks), kind)
            })
        }
        _ => Err(js.error("TypeError", "Unknown MCP server operation")),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CallKind {
    Runtime,
    Session,
    Tool,
}

async fn run<J: Js>(
    js: J,
    scope: Scope<J>,
    ([options, target, args, context], hooks): ([J::Value; 4], J::Value),
    kind: CallKind,
) -> JsResult<J> {
    let name = if kind == CallKind::Runtime {
        js.get(&target, "name")?
    } else {
        js.undefined()
    };
    let agent = if kind == CallKind::Runtime {
        js.get(&target, "agent")?
    } else {
        js.undefined()
    };
    let definition = if kind == CallKind::Session {
        js.get(&target, "definition")?
    } else {
        js.undefined()
    };
    let request = if kind == CallKind::Session {
        js.get(&target, "request")?
    } else {
        js.undefined()
    };
    let call = Call::new(js, (options, args, context), hooks, kind)?;
    if kind == CallKind::Tool {
        return call.tool(&scope, target).await;
    }
    if call.over_limit(call.args.clone(), "maxInputBytes")? {
        return call.limit_failure(true);
    }
    let deadline = call.deadline()?;
    let signal = &deadline.signal;
    let result = if kind == CallKind::Session {
        call.session(&scope, (&definition, request), signal).await
    } else {
        call.runtime(&scope, &agent, signal).await
    };
    let answer = match result {
        Ok(value) => Ok(value),
        Err(error) => {
            call.agent_failure(&scope, (kind, name, definition), (signal, error))
                .await
        }
    };
    deadline.dispose(js)?;
    answer
}

fn family<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let family = js.get(options, "integrationFamily")?;
    Ok(if js.nullish(&family) {
        js.string("mcp-web-server")
    } else {
        family
    })
}

struct Call<J: Js> {
    js: J,
    options: J::Value,
    args: J::Value,
    context: J::Value,
    hooks: J::Value,
    limits: J::Value,
    logging: Option<[J::Value; 2]>,
}

impl<J: Js> Call<J> {
    fn new(
        js: J,
        (options, args, context): (J::Value, J::Value, J::Value),
        hooks: J::Value,
        kind: CallKind,
    ) -> JsResult<J, Self> {
        let limits = support::limits(js, &options, &js.get(&hooks, "MCP_SERVER_DEFAULTS")?)?;
        use crate::mcp::handler::McpOperation;
        let label = if kind == CallKind::Tool {
            McpOperation::Tool
        } else {
            McpOperation::Agent
        }
        .label();
        let logger = js.get(&options, "logger")?;
        let logging = if js.is_undefined(&logger) {
            None
        } else {
            let operation = js.call(
                &hooks,
                "beginIntegrationOperation",
                &[logger, family(js, &options)?, js.string(label)],
            )?;
            let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
            Some([attempt, operation])
        };
        Ok(Self {
            js,
            options,
            args,
            context,
            hooks,
            limits,
            logging,
        })
    }

    fn terminal(&self, method: &str, args: &[J::Value]) -> JsResult<J, ()> {
        if let Some([attempt, operation]) = &self.logging {
            self.js.call(attempt, method, args)?;
            self.js.call(operation, method, args)?;
        }
        Ok(())
    }

    fn deadline(&self) -> JsResult<J, OperationScope<J>> {
        let js = self.js;
        OperationScope::open(
            js,
            js.get(&js.get(&self.context, "mcpReq")?, "signal")?,
            js.get(&self.limits, "operationTimeoutMs")?,
        )
    }

    fn over_limit(&self, value: J::Value, key: &str) -> JsResult<J, bool> {
        let js = self.js;
        let bytes = js.numeric(&support::bytes(js, value)?).unwrap_or_default();
        let limit = js.numeric(&js.get(&self.limits, key)?).unwrap_or_default();
        Ok(!crate::mcp::request_size_fits(bytes, limit))
    }

    fn limit_failure(&self, input: bool) -> JsResult<J> {
        let js = self.js;
        let key = if input { "maxInputBytes" } else { "maxOutputBytes" };
        let limit = js.numeric(&js.get(&self.limits, key)?).unwrap_or_default();
        let (code, message) = crate::mcp::agent_limit_failure(input, limit);
        self.failure(js.string(message.as_str()), code)
    }

    fn failure(&self, message: J::Value, code: &str) -> JsResult<J> {
        self.terminal("fail", &[self.js.string(code)])?;
        error_result(self.js, message, code)
    }

    async fn runtime(&self, scope: &Scope<J>, agent: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(signal, "throwIfAborted", &[])?;
        let arguments = [js.get(&self.args, "input")?, js.record(&[("signal", signal.clone())])?];
        let pending = effect::invoke(js, &self.hooks, (agent, "generate", &arguments), signal)?;
        let response = self.wait(scope, pending, signal).await?;
        self.complete(&response, None)
    }

    async fn session(
        &self,
        scope: &Scope<J>,
        (definition, request): (&J::Value, J::Value),
        signal: &J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        js.call(signal, "throwIfAborted", &[])?;
        let config = js.object()?;
        let conversation = js.get(&self.args, "conversationId")?;
        if !js.is_undefined(&conversation) {
            js.set(&config, "conversationId", &js.get(&self.args, "conversationId")?)?;
        }
        js.set(&config, "request", &request)?;
        js.set(&config, "call", &self.context)?;
        let pending = effect::invoke(js, &self.hooks, (definition, "createSession", &[config]), signal)?;
        let session = self.wait(scope, pending, signal).await?;
        let session_definition = js.get(&session, "definition")?;
        if !js.equal(
            &js.get(&session_definition, "id")?,
            &js.get(&js.get(definition, "agent")?, "id")?,
        ) {
            let export = js.get(definition, "name")?;
            let actual = js.get(&js.get(&session, "definition")?, "id")?;
            let expected = js.get(&js.get(definition, "agent")?, "id")?;
            let text = |value| -> JsResult<J, String> {
                Ok(js
                    .text(&js.call(&js.string(""), "concat", &[value])?)
                    .unwrap_or_default())
            };
            let message = js.string(&crate::mcp::exports::wrong_session(
                &text(export)?,
                &text(actual)?,
                &text(expected)?,
            ));
            return self.failure(message, "WRONG_AGENT_SESSION");
        }
        let input = js.get(&self.args, "input")?;
        js.call(signal, "throwIfAborted", &[])?;
        let options = js.record(&[("signal", signal.clone())])?;
        let pending = effect::invoke(js, &self.hooks, (&session, "run", &[input, options]), signal)?;
        let response = self.wait(scope, pending, signal).await?;
        if !js.truthy(&js.call(&self.hooks, "isJsonValue", &[js.get(&response, "outcome")?])?) {
            return self.failure(js.string("agent outcome was not lossless JSON"), "INVALID_AGENT_RESULT");
        }
        self.complete(&response, Some(&session))
    }

    fn complete(&self, response: &J::Value, session: Option<&J::Value>) -> JsResult<J> {
        let js = self.js;
        let text = js.get(response, "text")?;
        let text = if js.truthy(&text) {
            text
        } else {
            js.string("(empty response)")
        };
        let content = text_content(js, text)?;
        let structured = js.record(&[("text", js.get(response, "text")?)])?;
        for &key in crate::mcp::agent_result_fields(session.is_some()) {
            let owner = if key == "conversationId" {
                session.unwrap_or(response)
            } else {
                response
            };
            js.define(&structured, key, &js.get(owner, key)?)?;
        }
        let result = js.record(&[("content", content), ("structuredContent", structured)])?;
        if self.over_limit(result.clone(), "maxOutputBytes")? {
            return self.limit_failure(false);
        }
        self.terminal("success", &[])?;
        Ok(result)
    }

    async fn wait(&self, scope: &Scope<J>, pending: J::Value, signal: &J::Value) -> JsResult<J> {
        deadline::race(
            self.js,
            scope,
            (pending, signal),
            (
                self.js.get(&self.hooks, "waitForSettlement")?,
                self.js.get(&self.limits, "teardownTimeoutMs")?,
            ),
        )
        .await
    }

    async fn agent_failure(
        &self,
        scope: &Scope<J>,
        (kind, name, definition): (CallKind, J::Value, J::Value),
        (signal, error): (&J::Value, J::Error),
    ) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        let code = js.call(&self.hooks, "integrationErrorCode", std::slice::from_ref(&error))?;
        if js.truthy(&js.get(signal, "aborted")?) {
            self.terminal("abort", &[])?;
        } else {
            self.terminal("fail", &[code])?;
        }
        let name = if kind == CallKind::Session {
            js.get(&definition, "name")?
        } else {
            name
        };
        self.report(scope, ("agent", name, error.clone())).await?;
        let (code, public) = crate::mcp::handler::McpOperation::Agent.failure();
        let message = support::error_message(js, &self.options, error, public)?;
        error_result(js, message, code)
    }

    async fn report(&self, scope: &Scope<J>, (operation, name, error): (&str, J::Value, J::Value)) -> JsResult<J, ()> {
        let js = self.js;
        let id = js.get(&js.get(&self.context, "mcpReq")?, "id")?;
        let context = js.record(&[
            ("operation", js.string(operation)),
            ("exportName", name),
            ("requestId", js.global_call("String", &[id])?),
        ])?;
        support::report_error(
            js,
            scope,
            &self.options,
            (
                error,
                context,
                self.hooks.clone(),
                js.get(&self.limits, "observerTimeoutMs")?,
            ),
        )
        .await
    }
}

fn error_result<J: Js>(js: J, message: J::Value, code: &str) -> JsResult<J> {
    let text = js.call(&js.string("Error: "), "concat", std::slice::from_ref(&message))?;
    let error = js.record(&[("message", message), ("code", js.string(code))])?;
    js.record(&[
        ("isError", js.boolean(true)),
        ("content", text_content(js, text)?),
        ("structuredContent", js.record(&[("error", error)])?),
    ])
}

fn text_content<J: Js>(js: J, text: J::Value) -> JsResult<J> {
    js.array(&[js.record(&[("type", js.string("text")), ("text", text)])?])
}
