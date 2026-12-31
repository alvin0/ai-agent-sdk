// A prepared stream owns one Rust session. Keep its continuation and response
// reader with the executor, without bouncing through a JS callback registry.
use super::{Js, JsResult, Open, Rc, Scope, stopped};
use crate::{
    io::bridge::SyncEffects,
    js_glue::{host_effects, task_iterator},
    provider_http,
};

pub(in crate::js_glue) struct Operation<J: Js> {
    state: Rc<Open<J>>,
    copilot: Option<super::copilot::Dispatch<J>>,
    pub(in crate::js_glue) sample: Rc<std::cell::Cell<Option<f64>>>,
    pub(in crate::js_glue) packets: bool,
    logs_response: bool,
    timer: J::Value,
    capture: J::Value,
    pub(in crate::js_glue) channel: Option<Rc<crate::js_glue::promise::Channel<J>>>,
}

pub(super) fn bind<J: Js>(
    state: Rc<Open<J>>,
    (plan, caller): (super::copilot::Plan<J>, J::Value),
    body: provider_http::PreparedBody,
    api: &J::Value,
) -> JsResult<J> {
    let js = state.js;
    let redirect = js.get_static(api, "RedirectError")?;
    let timer = js.get_static(api, "waitForTimer")?;
    let capture = js.get_static(api, "captureHttpHeaders")?;
    let start = || {
        let sample = Rc::default();
        let logs_response = plan.operation.as_ref().is_ok_and(|op| op.logs_response());
        let packets = plan.operation.as_ref().is_ok_and(|op| op.packets());
        let (task, copilot) = plan.start((sync(js, Rc::clone(&sample)), body), caller.clone())?;
        let port = Operation {
            packets,
            logs_response,
            sample,
            copilot,
            state: Rc::clone(&state),
            timer,
            capture,
            channel: crate::js_glue::promise::Channel::new(js, js.get_static(api, "awaitProviderEffect")?)?,
        };
        task_iterator::provider(js, [caller.clone(), state.display_name.clone(), redirect], task, port)
    };
    let source = match start() {
        Ok(source) => source,
        Err(error) => {
            js.call_static(&state.teardown, "abort", &[stopped(js, &state.display_name)?])?;
            return Err(error);
        }
    };
    js.record_static(&[
        ("source", source),
        ("signal", caller),
        ("teardown", state.teardown.clone()),
        ("label", state.display_name.clone()),
    ])
}

pub(in crate::js_glue::provider) fn sync<J: Js>(js: J, sample: Rc<std::cell::Cell<Option<f64>>>) -> SyncEffects {
    let clock = move |name| {
        js.global_value(name)
            .and_then(|clock| js.call_static(&clock, "now", &[]))
            .ok()
            .and_then(|v| js.numeric(&v))
            .unwrap_or(f64::INFINITY)
    };
    SyncEffects {
        now: Box::new(move || clock("Date")),
        monotonic: Box::new(move || sample.get().unwrap_or_else(|| clock("performance"))),
        random: Box::new(move |out| {
            let bytes = host_effects::random(js, js.string(&out.len().to_string()))
                .and_then(|v| js.copy_effect_bytes(&v))
                .ok()
                .filter(|v| v.len() == out.len())
                .ok_or_else(|| crate::io::HostError::Other("Invalid entropy source".into()))?;
            out.copy_from_slice(&bytes);
            Ok(())
        }),
        // The prepared HTTP adapter does not install a separate diagnostic sink.
        log: Box::new(|_, _| {}),
    }
}

impl<J: Js> Operation<J> {
    pub(in crate::js_glue) fn local(
        &self,
        name: &str,
        value: &serde_json::Value,
    ) -> JsResult<J, Option<serde_json::Value>> {
        let Some(dispatch) = &self.copilot else { return Ok(None) };
        dispatch.advance(&self.state, name, value)
    }

    pub(in crate::js_glue) fn interrupt(&self, reason: &J::Value) -> JsResult<J, ()> {
        self.state
            .js
            .call_static(&self.state.teardown, "abort", std::slice::from_ref(reason))?;
        Ok(())
    }

    pub(in crate::js_glue) async fn sleep(&self, scope: &Scope<J>, ms: J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.state.js;
        host_effects::timers::sleep_loop(js, scope, ms, [self.timer.clone(), signal.clone(), js.boolean(false)]).await
    }

    pub(in crate::js_glue) fn failure(&self, error: J::Value) -> JsResult<J> {
        super::super::errors::failure(self.state.js, &self.state.hooks, error)
    }

    pub(in crate::js_glue) fn rehydrate(&self, error: &J::Value, resolved: J::Value) -> JsResult<J> {
        super::super::errors::resolved_fault(self.state.js, &self.state.hooks, error, resolved)
    }

    pub(in crate::js_glue) async fn call(
        &self,
        scope: &Scope<J>,
        name: &str,
        (value, signal): (J::Value, &J::Value),
    ) -> JsResult<J> {
        let state = &self.state;
        let js = state.js;
        match name {
            "body" => Rc::clone(state).body(scope, signal.clone()).await,
            "endpoint" => state.endpoint(),
            "startAttempt" => Rc::clone(state).start_attempt(scope, value, signal.clone()).await,
            "endAttempt" => {
                state.end_attempt(value)?;
                Ok(js.undefined())
            }
            "requestLog" => scope.wait_result(state.request_log(value)).await,
            "errorCode" => {
                let status = js.get_static(&value, "status")?;
                let detail = js.get_static(&value, "detail")?;
                let build = state
                    .build
                    .as_ref()
                    .ok_or_else(|| js.error("Error", "Missing provider build"))?;
                scope
                    .wait_result(js.invoke(&build.classifier, &js.undefined(), &[status, detail]))
                    .await
            }
            "parseDate" => js.call_static(&js.global_value("Date")?, "parse", &[value]),
            _ => Err(js.error("TypeError", "Unexpected prepared HTTP operation")),
        }
    }

    pub(in crate::js_glue) async fn exchange(
        &self,
        scope: &Scope<J>,
        (method, url): (&str, &str),
        (body, signal, redirect): (J::Value, &J::Value, &J::Value),
    ) -> JsResult<J, host_effects::ResponseParts<J::Value>> {
        let state = &self.state;
        let js = state.js;
        let url = js.string(url);
        let fetch = state.fetch_method()?;
        let pending = if let Some(encoded) = state.encoded.get() {
            let init = js.record_static(&[
                ("method", js.string(method)),
                ("headers", js.get_static(&state.connection, "headers")?),
                ("redirect", js.string("manual")),
                ("signal", state.signal(signal.clone())?),
                ("body", encoded.clone()),
            ])?;
            js.invoke(&fetch, &js.undefined(), &[url.clone(), init])
        } else {
            let init = js.record_static(&[
                ("method", js.string(method)),
                ("headers", js.undefined()),
                ("redirect", js.string("manual")),
            ])?;
            state.send((fetch, url.clone()), init, (signal.clone(), body))
        };
        let response = scope.wait_result(pending).await?;
        if js.truthy(&js.get_static(signal, "aborted")?) || host_effects::redirect(js, &response, &url)? {
            return host_effects::rejected_response(js, &response, redirect, signal);
        }
        let status = js.get_static(&response, "status")?;
        let headers = if self.logs_response {
            super::host::capture(js, response.clone(), true)?
        } else {
            let source = js.get_static(&response, "headers")?;
            let names = js.parse(js.string(&serde_json::json!(provider_http::TRANSPORT_HEADERS).to_string()))?;
            js.invoke(&self.capture, &js.undefined(), &[source, names])?
        };
        let stream = js.get_static(&response, "body")?;
        let body = if js.equal(&stream, &js.null()) {
            None
        } else {
            Some(host_effects::body::create(js, stream, js.undefined())?)
        };
        Ok((status, headers, body))
    }
}
