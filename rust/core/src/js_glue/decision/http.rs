use super::{Decision, Js, JsResult, Type, promise};

impl<J: Js> Decision<J> {
    pub(super) fn http_dispatch(&self, host: J::Value, request: J::Value, native: J::Value) -> JsResult<J> {
        let js = self.js;
        let driver = self.clone();
        promise(js, |scope| async move {
            let context = js.get(&request, "context")?;
            let signal = js.get(&request, "callerSignal")?;
            let provider = js.get(&request, "provider")?;
            let model = js.get(&request, "model")?;
            let path = js.get(&request, "path")?;
            let body = js.get(&request, "body")?;
            let mut timeout = js.get(&request, "timeout")?;
            let headers = js.get(&request, "publicHeaders")?;
            let decode = js.get(&request, "decode")?;
            let base = js.get(&host, "baseUrl")?;
            let label = js.get(&host, "label")?;
            let credential = js.get(&host, "credential")?;
            let max = js.get(&host, "maxResponse")?;
            let configured_headers = js.get(&host, "headers")?;
            let data = js.record(&[
                ("host", host.clone()),
                ("base", base.clone()),
                ("path", path.clone()),
                ("credential", credential),
                ("context", context),
                ("decode", decode.clone()),
            ])?;
            let callbacks = driver.http_callbacks(&data)?;
            let fetch = driver.method(&data, |driver, data, args| driver.http_fetch(data, args))?;
            if js.nullish(&timeout) {
                timeout = js.get(&host, "timeout")?;
            }
            let plan = js.record(&[
                ("op", js.string("http")),
                ("label", label),
                ("baseUrl", base),
                ("headers", configured_headers),
                ("maxResponse", max),
                ("provider", provider),
                ("model", model),
                ("path", path),
                ("body", body),
                ("timeout", timeout),
                ("publicHeaders", headers),
                ("customDecode", js.boolean(!js.is_undefined(&decode))),
            ])?;
            js.spread(&plan, native)?;
            js.define(&plan, "attribution", &driver.hook("attributionHeaders", &[])?)?;
            let host = js.record(&[
                ("callbacks", callbacks),
                ("preserveResponse", js.boolean(true)),
                ("fetch", fetch),
            ])?;
            let cancel = driver.normalized_signal(signal)?;
            let response = driver
                .await_cancelled(&scope, driver.run(plan, host, js.get(&cancel, "signal")?), &cancel)
                .await;
            driver.finish_http(&data, &decode, response)
        })
    }

    fn finish_http(&self, data: &J::Value, decode: &J::Value, response: JsResult<J>) -> JsResult<J> {
        let js = self.js;
        js.set(data, "closed", &js.boolean(true))?;
        self.end_aborted(js.get(data, "attempt")?)?;
        let response = response?;
        if js.truthy(decode) {
            let value = js.object()?;
            js.spread(&value, response)?;
            js.set(&value, "value", &js.get(data, "projected")?)?;
            Ok(value)
        } else {
            Ok(response)
        }
    }

    fn http_callbacks(&self, data: &J::Value) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.new_instance("Map", &[])?;
        let mut names = vec!["credential", "startAttempt", "endAttempt", "retryAfter"];
        if js.truthy(&js.get(data, "decode")?) {
            names.extend(["usage", "decode"]);
        }
        for name in names {
            let effect = self.method(data, move |driver, data, args| driver.http_effect(name, data, args))?;
            js.call(&callbacks, "set", &[js.string(name), effect])?;
        }
        Ok(callbacks)
    }

    fn http_effect(&self, name: &str, data: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let value = super::argument(js, args, 0);
        let signal = super::argument(js, args, 1);
        match name {
            "startAttempt" => self.start_attempt(data, value, signal),
            "credential" => self.http_credential(&data, signal),
            "endAttempt" => {
                let attempt = js.get(&data, "attempt")?;
                js.set(&data, "attempt", &js.undefined())?;
                js.opt_call(&attempt, "end", &[value])
            }
            "retryAfter" => self.retry_after(value),
            "usage" => js.call(&js.get(&data, "host")?, "readUsage", &[value]),
            _ => {
                let result = js.invoke(&js.get(&data, "decode")?, &js.undefined(), &[value])?;
                js.set(&data, "projected", &result)?;
                Ok(js.null())
            }
        }
    }

    fn http_credential(&self, data: &J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let credential = js.get(data, "credential")?;
        if js.type_of(&credential) == Type::String {
            return Ok(credential);
        }
        let logger = js.opt_get(&js.get(data, "context")?, "logger")?;
        let logger = if js.nullish(&logger) {
            js.get(&self.api, "logger")?
        } else {
            logger
        };
        js.invoke(&credential, &js.undefined(), &[signal, logger])
    }

    fn start_attempt(&self, data: J::Value, value: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let driver = self.clone();
        promise(js, |scope| async move {
            let context = js.get(&data, "context")?;
            js.opt_call(&context, "declareProviderAttemptAccounting", &[])?;
            let attempt = js.opt_get(&context, "startProviderAttempt")?;
            let pending = if js.nullish(&attempt) {
                Ok(js.undefined())
            } else {
                let request = js.object()?;
                js.spread(&request, value)?;
                let base = js.global_call("String", &[js.get(&data, "base")?])?;
                let url = js.call(&base, "concat", &[js.string("/"), js.get(&data, "path")?])?;
                let url = js.new_instance("URL", &[url])?;
                js.set(&request, "origin", &js.get(&url, "origin")?)?;
                js.invoke(&attempt, &context, &[request, signal.clone()])
            };
            let handle = scope.wait_result(pending).await?;
            if js.truthy(&js.get(&signal, "aborted")?) || js.truthy(&js.get(&data, "closed")?) {
                driver.end_aborted(handle.clone())?;
            } else {
                js.set(&data, "attempt", &handle)?;
            }
            if js.is_undefined(&handle) {
                Ok(js.null())
            } else {
                js.record(&[("traceparent", js.get(&handle, "traceparent")?)])
            }
        })
    }

    fn end_aborted(&self, attempt: J::Value) -> JsResult<J> {
        let js = self.js;
        js.opt_call(
            &attempt,
            "end",
            &[js.record(&[
                ("status", js.string("aborted")),
                ("dispatchState", js.string("not-sent")),
            ])?],
        )
    }

    fn retry_after(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let seconds = js.global_call("Number", std::slice::from_ref(&value))?;
        if let Some(delay) = js.numeric(&seconds).and_then(crate::decision::hooks::seconds_delay) {
            return Ok(js.number(delay));
        }
        let date = js.global_value("Date")?;
        let parsed = js.numeric(&js.call(&date, "parse", &[value])?).unwrap_or(f64::NAN);
        let now = js.numeric(&js.call(&date, "now", &[])?).unwrap_or(f64::NAN);
        Ok(js.number(crate::decision::hooks::date_delay(parsed, now)))
    }

    fn http_fetch(&self, data: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let url = super::argument(js, args, 0);
        let init = super::argument(js, args, 1);
        let init = if js.nullish(&init) { js.object()? } else { init };
        let body = js.get(&init, "body")?;
        let headers = js.get(&init, "headers")?;
        let request = js.object()?;
        js.copy_except(&request, &init, &["body", "headers"])?;
        js.set(&request, "redirect", &js.string("error"))?;
        js.set(
            &request,
            "headers",
            &js.call(&js.global_value("Object")?, "fromEntries", &[headers])?,
        )?;
        if js.is_instance(&body, &js.global_value("Uint8Array")?)? {
            let decoder = js.new_instance(
                "TextDecoder",
                &[js.string("utf-8"), js.record(&[("ignoreBOM", js.boolean(true))])?],
            )?;
            js.set(&request, "body", &js.call(&decoder, "decode", &[body])?)?;
        }
        js.call(&js.get(&data, "host")?, "fetch", &[url, request])
    }
}

pub(super) fn null_logger<J: Js>(js: J) -> JsResult<J> {
    let logger = js.object()?;
    let child = crate::js_glue::callback::bind_callback(js, &logger, |[logger, _, _]| Ok(logger))?;
    js.set(&logger, "child", &child)?;
    let log = js.function(move |_| Ok(js.undefined()))?;
    for name in ["trace", "debug", "info", "warn", "error", "fatal"] {
        js.set(&logger, name, &log)?;
    }
    js.call(&js.global_value("Object")?, "freeze", &[logger])
}
