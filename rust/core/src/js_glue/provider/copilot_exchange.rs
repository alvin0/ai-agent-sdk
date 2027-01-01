//! Credential I/O is a single operation. Request headers never enter a
//! serialized task and the response is read under independent resource limits.
use super::{
    codex_http,
    values::{freeze, js_value, json_value},
};
use crate::{
    js_glue::{
        Js, JsResult, Type,
        callback::CallbackScope,
        host_effects,
        promise::{Scope, promise, race_abort_discard},
    },
    provider_copilot::{exchange, tokens},
};
use serde_json::{Value, json};

struct Exchange<J: Js> {
    js: J,
    options: J::Value,
    hooks: J::Value,
}

pub(super) fn run<J: Js>(js: J, [github, options]: [J::Value; 2], hooks: J::Value) -> JsResult<J> {
    let op = Exchange { js, options, hooks };
    promise(js, move |scope| async move {
        let (hostname, url) = op.endpoint()?;
        let response = match op.fetch(&scope, &github, url).await {
            Ok(response) => response,
            Err(error) => return op.transport(&hostname, error),
        };
        let value = js.get_static(&github, "token")?;
        let extra = js.get_static(&op.options, "additionalSecrets")?;
        let extra = if js.nullish(&extra) {
            None
        } else {
            Some(crate::js_glue::iterable::collect(js, &extra)?)
        };
        let ok = js.truthy(&js.get_static(&response, "ok")?);
        let body = op.read(&scope, &response).await;
        if ok {
            match exchange::parse(&body?) {
                Ok(token) => freeze(js, js_value(js, &token)?),
                Err(fault) => op.fail(&fault),
            }
        } else {
            let mut secrets = js.array(&[value])?;
            if let Some(extra) = extra {
                secrets = js.call_static(&secrets, "concat", &[extra])?;
            }
            let secrets = json_value(js, secrets)?;
            let status = js.get_static(&response, "status")?;
            let status = js
                .text(&js.global_call("String", &[status])?)
                .and_then(|s| s.parse().ok())
                .unwrap_or_default();
            let detail = match body {
                Ok(body) => Some(exchange::redact(&body, Some(&secrets))),
                Err(error) => {
                    js.caught(error)?;
                    None
                }
            };
            op.fail(&exchange::status(status, &hostname, detail))
        }
    })
}

impl<J: Js> Exchange<J> {
    fn fail<T>(&self, fault: &Value) -> JsResult<J, T> {
        let js = self.js;
        Err(js.throw(js.call_static(&self.hooks, "rehydrate", &[js_value(js, fault)?])?))
    }

    fn endpoint(&self) -> JsResult<J, (String, J::Value)> {
        let js = self.js;
        // The tenant guard and issuer pin perform separate observable reads.
        let configured = js.get_static(&self.options, "githubApiBaseUrl")?;
        if !js.is_undefined(&configured)
            && let Ok(url) = js.new_instance("URL", &[configured])
        {
            let host = js.text(&js.get_static(&url, "hostname")?).unwrap_or_default();
            let fault = exchange::tenant(&host);
            if !fault.is_null() {
                return self.fail(&fault);
            }
        }
        let base = js.get_static(&self.options, "githubApiBaseUrl")?;
        let path = js.get_static(&self.hooks, "COPILOT_TOKEN_EXCHANGE_PATH")?;
        let default = js.get_static(&self.hooks, "DEFAULT_GITHUB_API_BASE_URL")?;
        if js.nullish(&base)
            && js.equal(&default, &js.string(tokens::ROOT))
            && js.equal(&path, &js.string(tokens::PATH))
        {
            return Ok((
                "api.github.com".into(),
                js.string(&format!("{}{}", tokens::ROOT, tokens::PATH)),
            ));
        }
        let pinned = js.call_static(
            &self.hooks,
            "issuerOf",
            &[js.string("githubApiBaseUrl"), base, default, self.options.clone()],
        )?;
        let url = js.call_static(&self.hooks, "copilotUrl", &[pinned.clone(), path])?;
        let origin = js.new_instance("URL", &[js.get_static(&pinned, "origin")?])?;
        let host = js.text(&js.get_static(&origin, "hostname")?).unwrap_or_default();
        Ok((host, url))
    }

    fn transport(&self, host: &str, error: J::Error) -> JsResult<J> {
        let js = self.js;
        let cause = js.caught(error)?;
        let signal = js.get_static(&self.options, "signal")?;
        if js.truthy(&js.opt_get_static(&signal, "aborted")?)
            || js.is_instance(&cause, &js.global_value("RangeError")?)?
            || js.is_instance(&cause, &js.get_static(&self.hooks, "AgentSdkError")?)?
                && matches!(
                    js.text(&js.opt_get_static(&cause, "code")?).as_deref(),
                    Some("COPILOT_REDIRECT_REJECTED" | "COPILOT_ENDPOINT_ORIGIN_INVALID")
                )
        {
            return Err(js.throw(cause));
        }
        let fault = js_value(js, &exchange::transport(host, Value::Null))?;
        // The host error is a live object, never an encoded fault even when it has a type field.
        let mut callbacks = CallbackScope::new(js);
        let resolve = callbacks.function(move |_| Ok(cause.clone()))?;
        Err(js.throw(js.call_static(&self.hooks, "rehydrate", &[fault, resolve])?))
    }

    fn limit(&self, key: &'static str, default: f64) -> JsResult<J, f64> {
        let js = self.js;
        let value = js.get_static(&self.options, key)?;
        if js.nullish(&value) {
            return Ok(default);
        }
        js.numeric(&value)
            .filter(|n| *n >= 1. && *n <= 9_007_199_254_740_991. && n.fract() == 0.)
            .ok_or_else(|| {
                js.error(
                    "RangeError",
                    &format!("Copilot HTTP {key} must be a positive safe integer"),
                )
            })
    }

    fn deadline(&self) -> JsResult<J> {
        let js = self.js;
        let source = js.global_value("AbortSignal")?;
        let timeout = js.call_static(
            &source,
            "timeout",
            &[js.number(self.limit("requestTimeoutMs", 30000.)?)],
        )?;
        if js.is_undefined(&js.get_static(&self.options, "signal")?) {
            return Ok(timeout);
        }
        js.call_static(
            &source,
            "any",
            &[js.array(&[js.get_static(&self.options, "signal")?, timeout])?],
        )
    }

    async fn fetch(&self, scope: &Scope<J>, github: &J::Value, url: J::Value) -> JsResult<J> {
        let js = self.js;
        let editor = js.get_static(&self.options, "editorHeaders")?;
        let headers = super::copilot_router::exchange_headers(js, github, editor)?;
        let signal = self.deadline()?;
        let fetch = js.get_static(&self.options, "fetch")?;
        let fetch = if js.nullish(&fetch) {
            js.global_value("fetch")?
        } else {
            fetch
        };
        if js.type_of(&fetch) != Type::Function {
            return Err(js.error("TypeError", "Copilot HTTP requires fetch"));
        }
        js.call_static(&signal, "throwIfAborted", &[])?;
        let init = js.record_static(&[
            ("method", js.string(tokens::METHOD)),
            ("headers", headers),
            ("signal", signal.clone()),
            ("redirect", js.string("manual")),
        ])?;
        let pending = js.invoke(&fetch, &js.undefined(), &[url.clone(), init])?;
        let pending = js.call_static(&js.global_value("Promise")?, "resolve", &[pending])?;
        let discard = js.function(move |[response, _, _]| {
            codex_http::cancel(js, &response)?;
            Ok(js.undefined())
        })?;
        let response = scope
            .wait_result(race_abort_discard(
                js,
                &pending,
                signal,
                ("Copilot HTTP request cancelled", discard),
            ))
            .await?;
        if host_effects::redirect(js, &response, &url)? {
            codex_http::cancel(js, &response)?;
            return self.fail(&json!({
                "type":"AgentSdkError","code":"COPILOT_REDIRECT_REJECTED",
                "message":"Copilot token exchange rejected a redirect before following it"
            }));
        }
        Ok(response)
    }

    async fn read(&self, scope: &Scope<J>, response: &J::Value) -> JsResult<J, String> {
        let js = self.js;
        let bytes = self.limit("maxResponseBytes", 1048576.)?;
        let chunks = self.limit("maxResponseChunks", 10000.)?;
        let headers = js.get_static(response, "headers")?;
        let length = js.call_static(&headers, "get", &[js.string("content-length")])?;
        let declared = js.numeric(&js.global_call("Number", &[length])?);
        if declared.is_some_and(|n| n.is_finite() && n > bytes) {
            codex_http::cancel(js, response)?;
            return Err(js.error(
                "RangeError",
                &format!("Copilot HTTP response exceeds the {bytes}-byte limit"),
            ));
        }
        if js.nullish(&js.get_static(response, "body")?) {
            return Ok(String::new());
        }
        let signal = self.deadline()?;
        let reader = js.call_static(&js.get_static(response, "body")?, "getReader", &[])?;
        let result = self.drain(scope, (&reader, &signal), (bytes, chunks)).await;
        let cancel = js.call_static(&reader, "cancel", &[])?;
        js.call_static(&cancel, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        js.call_static(&reader, "releaseLock", &[])?;
        result
    }

    async fn drain(
        &self,
        scope: &Scope<J>,
        (reader, signal): (&J::Value, &J::Value),
        (mut bytes, mut chunks): (f64, f64),
    ) -> JsResult<J, String> {
        let js = self.js;
        let mut body = Vec::new();
        loop {
            let next = scope
                .wait_or_abort(js.call_static(reader, "read", &[])?, signal)
                .await?;
            if js.truthy(&js.get_static(&next, "done")?) {
                break;
            }
            let value = js.get_static(&next, "value")?;
            if js.is_undefined(&value) {
                continue;
            }
            chunks -= 1.;
            bytes -= js
                .numeric(&js.get_static(&value, "byteLength")?)
                .unwrap_or(f64::INFINITY);
            if chunks < 0. || bytes < 0. {
                return Err(js.error(
                    "RangeError",
                    "Copilot HTTP response exceeds its configured resource limit",
                ));
            }
            body.extend(js.copy_bytes(&value)?);
        }
        Ok(String::from_utf8_lossy(body.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&body)).into_owned())
    }
}
