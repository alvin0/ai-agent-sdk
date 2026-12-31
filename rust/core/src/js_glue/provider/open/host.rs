use super::{Js, JsResult, Open, Rc, Type, promise};
use crate::provider_http::TRANSPORT_HEADERS;

impl<J: Js> Open<J> {
    pub(super) fn host(self: &Rc<Self>, callbacks: J::Value, retain: bool) -> JsResult<J> {
        let js = self.js;
        let host = js.record_static(&[("callbacks", callbacks)])?;
        if !js.is_undefined(&js.get_static(&self.input, "preparedBody")?) {
            js.define(&host, "preparedBody", &js.get_static(&self.input, "preparedBody")?)?;
        }
        let state = Rc::clone(self);
        let take_body = js.function(move |[response, _, _]| {
            let raw = js.truthy(&js.get_static(&state.pipeline, "raw")?);
            Ok(js.boolean(!raw || !js.truthy(&js.get_static(&response, "ok")?)))
        })?;
        let state = Rc::clone(self);
        let response_headers = js.function(move |[response, _, _]| state.response_headers(response))?;
        let fetch = if retain {
            self.capture_fetch()?
        } else {
            let state = Rc::clone(self);
            js.function(move |[url, init, _]| state.fetch(url, init))?
        };
        js.define(&host, "takeBody", &take_body)?;
        js.define(&host, "responseHeaders", &response_headers)?;
        js.define(&host, "fetch", &fetch)?;
        Ok(host)
    }

    fn capture_fetch(self: &Rc<Self>) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(self);
        js.function(move |[url, init, _]| {
            let state = Rc::clone(&state);
            promise(js, |scope| async move {
                let response = scope.wait_result(state.fetch(url, init)).await?;
                state.response.replace(response.clone());
                Ok(response)
            })
        })
    }

    fn fetch(&self, url: J::Value, init: J::Value) -> JsResult<J> {
        let js = self.js;
        let fetch = self.fetch_method()?;
        let init = if js.is_undefined(&init) { js.object()? } else { init };
        let signal = js.opt_get_static(&init, "signal")?;
        let body = js.get_static(&init, "body")?;
        let rest = js.object()?;
        js.spread(&rest, init)?;
        js.call(
            &js.global_value("Reflect")?,
            "deleteProperty",
            &[rest.clone(), js.string("body")],
        )?;
        self.send((fetch, url), rest, (signal, body))
    }

    pub(super) fn fetch_method(&self) -> JsResult<J> {
        let js = self.js;
        let fetch = js.get_static(&self.connection, "fetch")?;
        let fetch = if js.nullish(&fetch) {
            js.global_value("fetch")?
        } else {
            fetch
        };
        Ok(fetch)
    }

    pub(super) fn send(
        &self,
        (fetch, url): (J::Value, J::Value),
        rest: J::Value,
        (signal, body): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let signal = self.signal(if js.nullish(&signal) { js.undefined() } else { signal })?;
        let wire = self.wire.borrow().clone();
        let passthrough = js.truthy(&js.opt_get_static(&wire, "passthrough")?);
        if !passthrough {
            if let Some(build) = &self.build {
                build.release()?;
            } else {
                js.opt_call(&self.input, "releaseSerializedBody", &[])?;
            }
        }
        js.set_static(&rest, "headers", &js.get_static(&self.connection, "headers")?)?;
        js.set_static(&rest, "signal", &signal)?;
        if passthrough {
            js.set_static(&rest, "body", &js.get_static(&wire, "encoded")?)?;
        } else if js.is_instance(&body, &js.global_value("Uint8Array")?)? {
            let options = js.record_static(&[("ignoreBOM", js.boolean(true))])?;
            let decoder = js.new_instance("TextDecoder", &[js.string("utf-8"), options])?;
            js.set_static(&rest, "body", &js.call_static(&decoder, "decode", &[body])?)?;
        }
        js.invoke(&fetch, &js.undefined(), &[url, rest])
    }

    pub(super) fn response_headers(&self, response: J::Value) -> JsResult<J> {
        let js = self.js;
        capture(js, response, js.truthy(&js.get_static(&self.pipeline, "logResponse")?))
    }
}

pub(in crate::js_glue::provider) fn capture<J: Js>(js: J, response: J::Value, logging: bool) -> JsResult<J> {
    let headers = js.get_static(&response, "headers")?;
    let media = js.call_static(&headers, "get", &[js.string("content-type")])?;
    if logging
        && crate::provider_http::log_response_headers(
            js.truthy(&js.get_static(&response, "ok")?),
            js.type_of(&js.get_static(&response, "body")?) != Type::Null,
            js.text(&media).as_deref(),
        )
    {
        let entries = js.call_static(&headers, "entries", &[])?;
        return js.call(&js.global_value("Array")?, "from", &[entries]);
    }
    let names = TRANSPORT_HEADERS.map(|name| js.string(name));
    let mut selected = Vec::new();
    for name in names {
        let value = js.call_static(&headers, "get", std::slice::from_ref(&name))?;
        if js.type_of(&value) != Type::Null {
            selected.push(js.array(&[name, value])?);
        }
    }
    js.array(&selected)
}
