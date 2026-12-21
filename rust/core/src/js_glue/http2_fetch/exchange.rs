use super::{Client, Js, JsResult, fetch_failed};
use crate::js_glue::promise::{Deferred, settle};
use std::{cell::RefCell, rc::Rc};

pub(super) fn send<J: Js>(
    client: &Client<J>,
    lease: J::Value,
    prepared: J::Value,
    redirected: J::Value,
) -> JsResult<J> {
    let js = client.js;
    let signal = js.get(&prepared, "signal")?;
    let exchange = Exchange {
        client,
        lease,
        prepared,
        signal,
    };
    exchange.send(redirected)
}

struct Exchange<'a, J: Js> {
    client: &'a Client<J>,
    lease: J::Value,
    prepared: J::Value,
    signal: J::Value,
}

impl<J: Js> Exchange<'_, J> {
    fn send(&self, redirected: J::Value) -> JsResult<J> {
        let client = self.client;
        let js = client.js;
        if js.truthy(&js.get(&self.signal, "aborted")?) {
            js.call(&self.lease, "release", &[])?;
            return Err(js.throw(js.get(&self.signal, "reason")?));
        }
        let bytes = js.get(&self.prepared, "bytes")?;
        let upload = js.get(&self.prepared, "stream")?;
        let has_body = !js.is_undefined(&bytes) || !js.is_undefined(&upload);
        let stream = match self.send_headers(has_body) {
            Ok(stream) => stream,
            Err(error) => {
                let error = js.caught(error)?;
                js.call(&self.lease, "release", &[])?;
                return Err(js.throw(fetch_failed(js, error)?));
            }
        };

        js.call(
            &stream,
            "on",
            &[js.string("error"), js.function(move |_| Ok(js.undefined()))?],
        )?;
        self.watch_abort(&stream)?;
        if !js.is_undefined(&bytes) {
            js.call(&stream, "end", &[bytes])?;
        } else if !js.is_undefined(&upload) {
            self.upload(&stream, upload)?;
        }
        self.wait_for_headers(stream, redirected)
    }

    fn upload(&self, stream: &J::Value, upload: J::Value) -> JsResult<J, ()> {
        let client = self.client;
        let js = client.js;
        let readable = js.call(&js.get(&client.hooks, "Readable")?, "fromWeb", &[upload])?;
        let target = stream.clone();
        let failure = js.function(move |[error, _, _]| {
            if js.truthy(&error) {
                js.call(&target, "destroy", &[error])?;
            }
            Ok(js.undefined())
        })?;
        js.call(&client.hooks, "pipeline", &[readable, stream.clone(), failure])?;
        Ok(())
    }

    fn send_headers(&self, has_body: bool) -> JsResult<J> {
        let js = self.client.js;
        let session = js.get(&self.lease, "session")?;
        let headers = js.call(
            &self.client.hooks,
            "outgoingHeaders",
            std::slice::from_ref(&self.prepared),
        )?;
        let options = js.record(&[("endStream", js.boolean(!has_body))])?;
        js.call(&session, "request", &[headers, options])
    }

    fn watch_abort(&self, stream: &J::Value) -> JsResult<J, ()> {
        let js = self.client.js;
        let target = stream.clone();
        let caller = self.signal.clone();
        let owner = js.get(&self.prepared, "signalOwner")?;
        let cancel = js.get(&self.client.hooks, "cancelStream")?;
        let abort = js.function(move |_| {
            let owned = js.opt_get(&owner, "signal")?;
            let source = if js.nullish(&owned) { &caller } else { &owned };
            js.invoke(&cancel, &js.undefined(), &[target.clone(), js.get(source, "reason")?])
        })?;
        js.listen(&self.signal, &abort)?;
        let caller = self.signal.clone();
        let lease = self.lease.clone();
        let release = js.function(move |_| {
            js.unlisten(&caller, &abort)?;
            js.call(&lease, "release", &[])
        })?;
        js.call(stream, "once", &[js.string("close"), release])?;
        Ok(())
    }

    fn wait_for_headers(&self, stream: J::Value, redirected: J::Value) -> JsResult<J> {
        let client = self.client;
        let js = client.js;
        let signal = self.signal.clone();
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::new(js)?;
        let completion = Rc::new(RefCell::new(Some((resolve, reject))));
        let error_completion = Rc::clone(&completion);
        let fail = js.function(move |[error, _, _]| {
            let Some((_, rejected)) = error_completion.take() else {
                return Ok(js.undefined());
            };
            let error = if js.truthy(&js.get(&signal, "aborted")?) {
                js.get(&signal, "reason")?
            } else {
                fetch_failed(js, error)?
            };
            js.invoke(&rejected, &js.undefined(), &[error])
        })?;
        let reference = js.new_instance("WeakRef", std::slice::from_ref(&stream))?;
        let failed = fail.clone();
        let weak = reference.clone();
        let closed = js.function(move |_| {
            let target = js.call(&weak, "deref", &[])?;
            let code = js.global_call("String", &[js.get(&target, "rstCode")?])?;
            let code = js.text(&code).unwrap_or_default();
            let error = js.new_instance("Error", &[js.string(&format!("HTTP/2 stream closed (code {code})"))])?;
            js.invoke(&failed, &js.undefined(), &[error])
        })?;
        js.call(&stream, "once", &[js.string("error"), fail.clone()])?;
        js.call(&stream, "once", &[js.string("close"), closed.clone()])?;

        let request = js.record(&[
            ("method", js.get(&self.prepared, "method")?),
            ("url", js.get(&self.prepared, "url")?),
            ("redirected", redirected),
        ])?;
        let options = js.record(&[
            ("waiting", js.get(&self.lease, "unhold")?),
            ("reading", js.get(&self.lease, "hold")?),
            ("timeoutMs", client.body_timeout.clone()),
        ])?;
        let create = js.get(&client.hooks, "createResponse")?;
        let respond = js.function(move |[headers, _, _]| {
            let target = js.call(&reference, "deref", &[])?;
            js.call(&target, "off", &[js.string("error"), fail.clone()])?;
            js.call(&target, "off", &[js.string("close"), closed.clone()])?;
            if let Some((resolve, reject)) = completion.take() {
                let response = js.invoke(
                    &create,
                    &js.undefined(),
                    &[target, headers, request.clone(), options.clone()],
                );
                settle(js, &resolve, &reject, response);
            }
            Ok(js.undefined())
        })?;
        js.call(&stream, "once", &[js.string("response"), respond])?;
        Ok(promise)
    }
}
