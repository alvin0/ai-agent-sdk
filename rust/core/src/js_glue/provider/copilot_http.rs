use super::super::{
    Js, JsResult,
    promise::{Deferred, promise},
};
use std::{cell::RefCell, rc::Rc};

pub(super) fn http<J: Js>(js: J, [action, args, _]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let http = Http { js, hooks };
    let first = js.get_static(&args, "0")?;
    let second = js.get_static(&args, "1")?;
    match js.text(&action).as_deref() {
        Some("issuer") => {
            let configured = second;
            let value = if js.nullish(&configured) {
                js.get_static(&args, "2")?
            } else {
                configured
            };
            let options = js.get_static(&args, "3")?;
            http.issuer(first, value, &options)
        }
        Some("path") => http.path(first, second),
        Some("positive") => http.positive(first, second),
        Some("fetch") => http.fetch(first, second),
        Some("read") => http.read(first, second),
        Some("race") => http.race(first, second, js.get_static(&args, "2")?),
        _ => Err(js.error("TypeError", "Unknown Copilot HTTP operation")),
    }
}

pub(super) struct Http<J: Js> {
    pub js: J,
    pub hooks: J::Value,
}

impl<J: Js> Http<J> {
    fn policy(&self, operation: &str, fields: J::Value, cause: J::Value) -> JsResult<J> {
        super::copilot_runtime::policy((self.js, &self.hooks), operation, [fields, cause], None)
    }

    fn url(&self, input: J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let js = self.js;
        let parsed = (|| {
            let url = js.new_instance("URL", &[input])?;
            let credentials =
                js.truthy(&js.get_static(&url, "username")?) || js.truthy(&js.get_static(&url, "password")?);
            js.record_static(&[
                ("href", js.get_static(&url, "href")?),
                ("origin", js.get_static(&url, "origin")?),
                ("protocol", js.get_static(&url, "protocol")?),
                ("credentials", js.boolean(credentials)),
            ])
        })();
        match parsed {
            Ok(url) => Ok((url, js.undefined())),
            Err(cause) => Ok((js.undefined(), js.caught(cause)?)),
        }
    }

    pub(super) fn issuer(&self, field: J::Value, value: J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let (url, cause) = self.url(value)?;
        let fields = js.record_static(&[
            ("field", field),
            ("url", url),
            ("allowInsecureIssuer", js.get_static(options, "allowInsecureIssuer")?),
        ])?;
        let issuer = self.policy("issuer", fields, cause)?;
        js.call(&js.global_value("Object")?, "freeze", &[issuer])
    }

    pub(super) fn path(&self, pinned: J::Value, path: J::Value) -> JsResult<J> {
        let js = self.js;
        let fields = js.record_static(&[("path", path)])?;
        js.spread(&fields, pinned.clone())?;
        let value = self.policy("path", fields, js.undefined())?;
        let (url, cause) = self.url(value)?;
        let fields = js.record_static(&[
            ("field", js.get_static(&pinned, "field")?),
            ("url", url),
            ("pinned", js.get_static(&pinned, "origin")?),
        ])?;
        self.policy("pathOrigin", fields, cause)
    }

    pub(super) fn positive(&self, value: J::Value, field: J::Value) -> JsResult<J> {
        let js = self.js;
        let value = if js.is_undefined(&value) || js.numeric(&value).is_some_and(f64::is_finite) {
            value
        } else {
            js.global_call("String", &[value])?
        };
        self.policy(
            "positiveInteger",
            js.record_static(&[("value", value), ("field", field)])?,
            js.undefined(),
        )
    }

    fn fetch(self, request: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        promise(js, move |scope| async move {
            let (task, response) = self.fetch_task(request, options)?;
            scope.wait_result(Ok(task)).await?;
            response
                .take()
                .ok_or_else(|| js.error("Error", "Copilot fetch effect returned no response"))
        })
    }

    fn fetch_task(&self, request: J::Value, options: J::Value) -> JsResult<J, (J::Value, ResponseSlot<J>)> {
        let js = self.js;
        let (url, cause) = self.url(js.get_static(&request, "url")?)?;
        let operation = js.get_static(&request, "operation")?;
        let pinned = js.get_static(&request, "pinned")?;
        let fields = js.record_static(&[
            ("url", url),
            ("operation", operation),
            ("pinned", js.get_static(&pinned, "origin")?),
            ("field", js.get_static(&pinned, "field")?),
        ])?;
        let url = self.policy("target", fields, cause)?;
        let fetch = js.get_static(&options, "fetch")?;
        let fetch = if js.nullish(&fetch) {
            js.global_value("fetch")?
        } else {
            fetch
        };
        let request_copy = js.object()?;
        js.spread(&request_copy, request)?;
        js.set_static(&request_copy, "url", &url)?;
        let options_copy = js.object()?;
        js.spread(&options_copy, options)?;
        let response = Rc::new(RefCell::new(None));
        let capture = Rc::clone(&response);
        let save_response = js.function(move |[value, _, _]| {
            capture.replace(Some(value));
            Ok(js.undefined())
        })?;
        js.set_static(&options_copy, "fetch", &fetch)?;
        let task = js.call(
            &self.hooks,
            "copilotFetchTask",
            &[request_copy, options_copy, save_response],
        )?;
        Ok((task, response))
    }

    fn read(self, response: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        promise(js, move |scope| async move {
            let max_bytes = self.limit(&options, "maxResponseBytes", "bytes")?;
            self.limit(&options, "maxResponseChunks", "chunks")?;
            let length = js.call(
                &js.get_static(&response, "headers")?,
                "get",
                &[js.string("content-length")],
            )?;
            let fields = js.record_static(&[
                ("length", js.global_call("Number", &[length])?),
                ("maxBytes", max_bytes.clone()),
            ])?;
            if js.truthy(&self.policy("declaredSize", fields, js.undefined())?) {
                scope.wait_result(self.cancel_body(&response)).await?;
                let max_bytes = js.global_call("String", &[max_bytes])?;
                let max_bytes = js.text(&max_bytes).unwrap_or_default();
                return Err(js.error(
                    "RangeError",
                    &format!("Copilot HTTP response exceeds the {max_bytes}-byte limit"),
                ));
            }
            scope
                .wait_result(js.call_static(&self.hooks, "readResponseThroughBridge", &[response, options]))
                .await
        })
    }

    fn cancel_body(&self, response: &J::Value) -> JsResult<J> {
        let js = self.js;
        let body = js.get_static(response, "body")?;
        if js.nullish(&body) {
            return Ok(js.undefined());
        }
        let cancel = js.call_static(&body, "cancel", &[])?;
        let cancel = js.call_static(&cancel, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        js.call_static(&self.hooks, "waitForSettlement", &[cancel, js.number(30_000.0)])
    }

    fn limit(&self, options: &J::Value, name: &str, default: &str) -> JsResult<J> {
        let value = self.js.get(options, name)?;
        let value = if self.js.nullish(&value) {
            self.js.get(&self.hooks, default)?
        } else {
            value
        };
        self.positive(value, self.js.string(name))
    }

    pub(super) fn race(self, pending: J::Value, signal: J::Value, abandoned: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            let late = js.function(move |[value, _, _]| abandon(js, &abandoned, value))?;
            let ignore = js.function(move |_| Ok(js.undefined()))?;
            js.call_static(&pending, "then", &[late, ignore])?;
            let reason = abort_reason(js, &self.hooks, &signal)?;
            return js.call(&js.global_value("Promise")?, "reject", &[reason]);
        }
        let deferred = Deferred::new(js)?;
        let listener = Rc::new(RefCell::new(None));
        let on_abort = Rc::downgrade(&listener);
        let reject = deferred.reject.clone();
        let cancel_signal = signal.clone();
        let cancel = js.function(move |_| {
            if let Some(listener) = on_abort.upgrade() {
                unlisten(js, &cancel_signal, &listener)?;
                let reason = abort_reason(js, &self.hooks, &cancel_signal)?;
                js.invoke(&reject, &js.undefined(), &[reason])?;
            }
            Ok(js.undefined())
        })?;
        listener.replace(Some(cancel.clone()));
        js.listen(&signal, &cancel)?;
        let fail_signal = signal.clone();
        let fail_listener = Rc::clone(&listener);
        let rejected = js.function(move |[error, _, _]| {
            unlisten(js, &fail_signal, &fail_listener)?;
            js.invoke(&deferred.reject, &js.undefined(), &[error])
        })?;
        let fulfilled = js.function(move |[value, _, _]| {
            unlisten(js, &signal, &listener)?;
            if js.truthy(&js.get_static(&signal, "aborted")?) {
                abandon(js, &abandoned, value.clone())?;
            }
            js.invoke(&deferred.resolve, &js.undefined(), &[value])
        })?;
        js.call_static(&pending, "then", &[fulfilled, rejected])?;
        Ok(deferred.promise)
    }
}

type ResponseSlot<J> = Rc<RefCell<Option<<J as Js>::Value>>>;

fn unlisten<J: Js>(js: J, signal: &J::Value, listener: &RefCell<Option<J::Value>>) -> JsResult<J, ()> {
    if let Some(callback) = listener.take() {
        js.unlisten(signal, &callback)?;
    }
    Ok(())
}

fn abandon<J: Js>(js: J, callback: &J::Value, value: J::Value) -> JsResult<J> {
    if !js.nullish(callback) {
        js.invoke(callback, &js.undefined(), &[value])?;
    }
    Ok(js.undefined())
}

fn abort_reason<J: Js>(js: J, hooks: &J::Value, signal: &J::Value) -> JsResult<J> {
    let reason = js.get_static(signal, "reason")?;
    if !js.nullish(&reason) {
        return Ok(reason);
    }
    js.construct(
        &js.get_static(hooks, "AgentSdkError")?,
        &[
            js.string("Copilot HTTP request aborted"),
            js.get_static(hooks, "aborted")?,
        ],
    )
}
