use super::{Js, JsResult, invoke, policy};
use crate::js_glue::{
    agent::overlay,
    callback::{bind_callback, call_value},
    promise::{Scope, promise, race_abort},
};

mod stream;

const JSON: &str = "application/json";
const SSE: &str = "text/event-stream";

pub(super) fn install<J: Js>(js: J, pending: J::Value, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let url = js.get(args, "1")?;
    let fetch = js.get(args, "2")?;
    promise(js, |scope| async move {
        let transport = scope.wait_result(Ok(pending)).await?;
        if !js.equal(&js.get(&transport, "protocolVersion")?, &js.string("1.0")) {
            return Ok(transport);
        }
        let data = js.record(&[("url", url), ("fetch", fetch), ("hooks", hooks), ("id", js.number(1.0))])?;
        let unary = bind_callback(js, &data, move |[data, input, options]| {
            promise(js, |scope| async move {
                Request::new(js, data, options)?.unary(&scope, input).await
            })
        })?;
        let stream = bind_callback(js, &data, move |[data, input, options]| {
            stream::open(js, data, input, options)
        })?;
        js.set(&transport, "sendMessage", &unary)?;
        js.set(&transport, "sendMessageStream", &stream)?;
        Ok(transport)
    })
}

struct Request<J: Js> {
    js: J,
    data: J::Value,
    hooks: J::Value,
    options: J::Value,
}

impl<J: Js> Request<J> {
    fn new(js: J, data: J::Value, options: J::Value) -> JsResult<J, Self> {
        Ok(Self {
            js,
            hooks: js.get(&data, "hooks")?,
            options,
            data,
        })
    }

    fn id(&self) -> JsResult<J> {
        let js = self.js;
        let value = js.get(&self.data, "id")?;
        js.set(
            &self.data,
            "id",
            &js.number(js.numeric(&value).unwrap_or_default() + 1.0),
        )?;
        Ok(value)
    }

    fn signal(&self) -> JsResult<J> {
        self.js.opt_get(&self.options, "signal")
    }

    async fn fetch(
        &self,
        scope: &Scope<J>,
        (input, id): (J::Value, &J::Value),
        (method, accept): (&str, &str),
    ) -> JsResult<J> {
        let js = self.js;
        let loaded = scope.wait_result(invoke(js, &self.hooks, "loadCodec", &[])).await?;
        let params = js.call(&js.get(&loaded, "SendMessageRequest")?, "toJSON", &[input])?;
        let body = policy(js, "rpcRequest", &[js.string(method), params, id.clone()])?;
        let signal = self.signal()?;
        effect(js, scope, ("fetchRpc", signal.clone()), || {
            let fetch = js.get(&self.data, "fetch")?;
            let fetch = if js.nullish(&fetch) {
                js.global_value("fetch")?
            } else {
                fetch
            };
            let headers = overlay(
                js,
                js.opt_get(&self.options, "serviceParameters")?,
                &[("Content-Type", js.string(JSON)), ("Accept", js.string(accept))],
            )?;
            let init = js.record(&[
                ("method", js.string("POST")),
                ("headers", headers),
                ("body", js.stringify(body)?),
            ])?;
            if !js.is_undefined(&signal) {
                js.define(&init, "signal", &signal)?;
            }
            js.invoke(&fetch, &js.undefined(), &[js.get(&self.data, "url")?, init])
        })
        .await
    }

    async fn unary(&self, scope: &Scope<J>, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let method = "SendMessage";
        let id = self.id()?;
        let response = self.fetch(scope, (input, &id), (method, JSON)).await?;
        let raw = self.read_unary(scope, response, method).await?;
        let result = self.result(raw, id, (method, false))?;
        let response = js.call(&js.get(&self.hooks, "SendMessageResponse")?, "fromJSON", &[result])?;
        let payload = js.get(&response, "payload")?;
        if js.is_undefined(&payload) {
            return Err(js.error("Error", "Invalid response: missing payload"));
        }
        js.get(&payload, "value")
    }

    fn result(&self, raw: J::Value, id: J::Value, (method, streaming): (&str, bool)) -> JsResult<J> {
        let js = self.js;
        let reply = policy(
            js,
            "rpcDecode",
            &[raw.clone(), id, js.string(method), js.boolean(streaming)],
        )?;
        if js.truthy(&js.get(&reply, "syntax")?) {
            return syntax_failure(js, raw, streaming);
        }
        let remote = js.get(&reply, "rpcError")?;
        let cause = if js.is_undefined(&remote) {
            None
        } else {
            Some(self.remote_error(remote)?)
        };
        let message = js.get(&reply, "message")?;
        if !js.is_undefined(&message) {
            return throw_error(js, message, cause);
        }
        if let Some(cause) = cause
            && !js.is_undefined(&cause)
        {
            return Err(js.throw(cause));
        }
        js.get(&reply, "result")
    }

    fn remote_error(&self, error: J::Value) -> JsResult<J> {
        invoke(self.js, &self.hooks, "fromJsonRpcErrorResponse", &[error])
    }

    async fn read_unary(&self, scope: &Scope<J>, response: J::Value, method: &str) -> JsResult<J> {
        let js = self.js;
        // Keep the full HTTP error handling within the cancellable operation.
        effect(js, scope, ("readRpc", self.signal()?), || {
            let hooks = self.hooks.clone();
            let method = method.to_owned();
            promise(js, |scope| async move {
                let request = Self {
                    js,
                    hooks,
                    data: js.undefined(),
                    options: js.undefined(),
                };
                request.unary_body(&scope, &response, &method).await
            })
        })
        .await
    }

    async fn unary_body(&self, scope: &Scope<J>, response: &J::Value, method: &str) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(response, "ok")?) {
            return scope.wait_result(js.call(response, "text", &[])).await;
        }
        let mut body = js.string("(empty or non-JSON response)");
        let parsed = async {
            body = scope.wait_result(js.call(response, "text", &[])).await?;
            js.parse(body.clone())
        }
        .await;
        if let Ok(envelope) = &parsed
            && js.truthy(&js.get(envelope, "jsonrpc")?)
            && js.truthy(&js.get(envelope, "error")?)
        {
            return Err(js.throw(self.remote_error(envelope.clone())?));
        }
        let cause = parsed.err().map(|error| js.caught(error)).transpose()?;
        let message = format!(
            "HTTP error for {method}! Status: {}. Response: {}",
            status(js, response)?,
            string(js, body)?
        );
        throw_error(js, js.string(&message), cause)
    }

    async fn establish(&self, scope: &Scope<J>, response: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let response = response.clone();
        let hooks = self.hooks.clone();
        effect(js, scope, ("establishSse", self.signal()?), || {
            promise(js, |scope| async move {
                let request = Self {
                    js,
                    hooks,
                    data: js.undefined(),
                    options: js.undefined(),
                };
                request.stream_body(&scope, &response).await
            })
        })
        .await?;
        Ok(())
    }

    async fn stream_body(&self, scope: &Scope<J>, response: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(response, "ok")?) {
            let content = js.call(&js.get(response, "headers")?, "get", &[js.string("Content-Type")])?;
            if js.text(&content).is_some_and(|value| value.starts_with(SSE)) {
                return Ok(js.undefined());
            }
        }
        let mut body = js.string("");
        let parsed: JsResult<J, ()> = async {
            body = scope.wait_result(js.call(response, "text", &[])).await?;
            let envelope = js.parse(body.clone())?;
            if js.truthy(&js.get(&envelope, "error")?) {
                return Err(js.throw(self.remote_error(envelope)?));
            }
            Ok(())
        }
        .await;
        if let Err(error) = parsed {
            let error = js.caught(error)?;
            if js.is_instance(&error, &js.global_value("Error")?)?
                && !js.equal(&js.get(&error, "name")?, &js.string("SyntaxError"))
            {
                return Err(js.throw(error));
            }
        }
        let method = "SendStreamingMessage";
        if !js.truthy(&js.get(response, "ok")?) {
            let body = if js.truthy(&body) {
                string(js, body)?
            } else {
                "(empty)".to_owned()
            };
            return Err(js.error(
                "Error",
                &format!(
                    "HTTP error establishing stream for {method}: {}. Response: {body}",
                    status(js, response)?
                ),
            ));
        }
        Err(js.error(
            "Error",
            &format!("Invalid response Content-Type for SSE stream for {method}. Expected 'text/event-stream'."),
        ))
    }
}

async fn effect<J: Js>(
    js: J,
    scope: &Scope<J>,
    (name, signal): (&str, J::Value),
    invoke: impl FnOnce() -> JsResult<J>,
) -> JsResult<J> {
    call_value(js, scope, name, || {
        if js.is_undefined(&signal) {
            return invoke();
        }
        let signal = js.combine_abort_signals(&[signal])?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            return Err(js.throw(js.get(&signal, "reason")?));
        }
        let result = js.call(&js.global_value("Promise")?, "resolve", &[invoke()?])?;
        race_abort(js, &result, signal, "A2A operation aborted")
    })
    .await
}

fn syntax_failure<J: Js>(js: J, raw: J::Value, streaming: bool) -> JsResult<J> {
    let Err(error) = js.parse(raw.clone()) else {
        return Err(js.error("SyntaxError", "Invalid A2A JSON-RPC response"));
    };
    if !streaming {
        return Err(error);
    }
    let cause = js.caught(error)?;
    let detail = if js.is_instance(&cause, &js.global_value("Error")?)? {
        string(js, js.get(&cause, "message")?)?
    } else {
        "Unknown error".to_owned()
    };
    let head = js.call(&raw, "substring", &[js.number(0.0), js.number(100.0)])?;
    let message = js.call(
        &js.string("Failed to parse SSE event data: \""),
        "concat",
        &[head, js.string(&format!("...\". Original error: {detail}"))],
    )?;
    throw_error(js, message, Some(cause))
}

fn string<J: Js>(js: J, value: J::Value) -> JsResult<J, String> {
    Ok(js.text(&js.global_call("String", &[value])?).unwrap_or_default())
}

fn status<J: Js>(js: J, response: &J::Value) -> JsResult<J, String> {
    Ok(format!(
        "{} {}",
        string(js, js.get(response, "status")?)?,
        string(js, js.get(response, "statusText")?)?
    ))
}

fn throw_error<J: Js>(js: J, message: J::Value, cause: Option<J::Value>) -> JsResult<J> {
    let mut args = vec![message];
    if let Some(cause) = cause {
        args.push(js.record(&[("cause", cause)])?);
    }
    Err(js.throw(js.new_instance("Error", &args)?))
}
