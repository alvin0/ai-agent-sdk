use super::adapter::Build;

mod copilot;
mod host;
pub(in crate::js_glue) mod operation;
mod plan;

use super::{Js, JsResult, fuse, handler, log_record, promise, stopped, task_options};
use crate::js_glue::{Type, promise::Scope};
use std::{cell::RefCell, rc::Rc};

struct Open<J: Js> {
    js: J,
    input: J::Value,
    build: Option<Build<J>>,
    connection: J::Value,
    context: J::Value,
    display_name: J::Value,
    pipeline: J::Value,
    teardown: J::Value,
    hooks: J::Value,
    attempt: RefCell<J::Value>,
    terminal: RefCell<J::Value>,
    encoded: std::cell::OnceCell<J::Value>,
    wire: RefCell<J::Value>,
    response: RefCell<J::Value>,
}

pub(super) struct Admission<V> {
    pub input: V,
    pub connection: V,
    pub context: V,
    pub display_name: V,
    pub signal: V,
}

impl<V> Admission<V> {
    fn start<J: Js<Value = V>>(
        self,
        js: J,
        [pipeline, hooks]: [V; 2],
        build: Option<Build<J>>,
    ) -> JsResult<J, (Rc<Open<J>>, V)> {
        let Self {
            input,
            connection,
            context,
            display_name,
            signal,
        } = self;
        let caller = fuse(js, &[js.get_static(&connection, "signal")?, signal])?;
        let state = Rc::new(Open {
            build,
            js,
            input,
            connection,
            context,
            display_name,
            pipeline,
            hooks,
            teardown: js.new_instance("AbortController", &[])?,
            attempt: RefCell::new(js.undefined()),
            terminal: RefCell::new(js.undefined()),
            encoded: Default::default(),
            wire: RefCell::new(js.undefined()),
            response: RefCell::new(js.undefined()),
        });
        Ok((state, caller))
    }
}

pub(super) struct Pipeline<'a, V> {
    pub bounds: &'a serde_json::Value,
    pub idle: V,
    pub codec: V,
    pub log_response: bool,
}

impl<V> Pipeline<'_, V> {
    pub(super) fn publish<J: Js<Value = V>>(self, js: J) -> JsResult<J> {
        let limits = super::values::js_value(js, self.bounds)?;
        js.set_static(&limits, "idleTimeoutMs", &self.idle)?;
        js.record_static(&[
            ("limits", limits),
            ("codec", self.codec),
            ("logResponse", js.boolean(self.log_response)),
        ])
    }
}

pub(super) fn prepared<J: Js>(
    js: J,
    setup: Admission<J::Value>,
    (pipeline, hooks, provider, model): (Pipeline<'_, J::Value>, J::Value, J::Value, J::Value),
    build: Build<J>,
) -> JsResult<J> {
    let (body, api) = build.resources();
    let dual = build.dual()?;
    let bounds = super::transport_config::transport(js, &setup.connection, &hooks)?;
    let (state, caller) = setup.start(js, [js.undefined(), hooks], Some(build))?;
    let plan = copilot::Plan::admit(&state, [provider, model], &api, (pipeline, bounds, dual))?;
    if dual && let (Some(build), Ok(operation)) = (&state.build, &plan.operation) {
        build.remember([&state.context, &state.display_name, &state.hooks], operation);
    }
    operation::bind(state, (plan, caller), body, &api)
}

pub(super) fn resume<J: Js>(
    js: J,
    setup: Admission<J::Value>,
    (hooks, build): (J::Value, Build<J>),
    (operation, encoded): (Rc<crate::provider_http::copilot::Operation>, J::Value),
) -> JsResult<J> {
    let (body, api) = build.resources();
    let (state, caller) = setup.start(js, [js.undefined(), hooks], Some(build))?;
    let _ = state.encoded.set(encoded);
    let plan = copilot::Plan {
        operation: Ok(operation),
        dual: true,
    };
    operation::bind(state, (plan, caller), body, &api)
}

pub(super) fn open<J: Js>(js: J, [input, pipeline, callbacks]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let connection = js.get_static(&input, "connection")?;
    let context = js.get_static(&input, "context")?;
    let display_name = js.get_static(&input, "displayName")?;
    let provider = js.get_static(&input, "provider")?;
    let model = js.get_static(&input, "model")?;
    let limits = super::transport_config::limits(js, connection.clone(), &hooks)?;
    let signal = js.get_static(&input, "signal")?;
    let setup = Admission {
        input,
        connection,
        context,
        display_name,
        signal,
    };
    let (state, caller) = setup.start(js, [pipeline, hooks], None)?;
    state.callbacks(&callbacks)?;
    // JSON and raw sessions expose Response to their decoder. The SSE task
    // consumes it directly, so no second promise or response slot is needed.
    let retain =
        js.truthy(&js.get_static(&state.pipeline, "raw")?) || js.truthy(&js.get_static(&state.pipeline, "json")?);
    let host = state.host(callbacks, retain)?;
    let options = task_options(js, caller.clone(), &state.display_name, state.hooks.clone())?;
    let plan = state.plan(provider, model, &limits)?;
    let signal = fuse(js, &[caller, js.get_static(&state.teardown, "signal")?])?;
    let closing = Rc::clone(&state);
    let close = js.function(move |_| {
        let closing = Rc::clone(&closing);
        promise(js, |scope| closing.close(scope))
    })?;
    let bridge = js.record_static(&[
        ("host", host),
        ("plan", plan),
        ("taskOptions", options),
        ("limits", limits),
    ])?;
    if retain {
        state.expose_response(&bridge)?;
    }
    js.set_static(&bridge, "signal", &signal)?;
    js.set_static(&bridge, "close", &close)?;
    Ok(bridge)
}

impl<J: Js> Open<J> {
    fn expose_response(self: &Rc<Self>, bridge: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let response_state = Rc::clone(self);
        let response = js.function(move |_| Ok(response_state.response.borrow().clone()))?;
        js.call(
            &js.global_value("Object")?,
            "defineProperty",
            &[
                bridge.clone(),
                js.string("response"),
                js.record_static(&[
                    ("get", response),
                    ("enumerable", js.boolean(true)),
                    ("configurable", js.boolean(true)),
                ])?,
            ],
        )?;
        Ok(())
    }

    fn callbacks(self: &Rc<Self>, callbacks: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let state = Rc::clone(self);
        handler(js, callbacks, "body", move |[_, signal, _]| {
            let state = Rc::clone(&state);
            promise(js, |scope| async move { state.body(&scope, signal).await })
        })?;

        let state = Rc::clone(self);
        handler(js, callbacks, "endpoint", move |_| state.endpoint())?;
        handler(js, callbacks, "parseDate", move |[value, _, _]| {
            js.call(&js.global_value("Date")?, "parse", &[value])
        })?;
        if js.truthy(&js.get_static(&self.input, "errorCode")?) {
            let state = Rc::clone(self);
            handler(js, callbacks, "errorCode", move |[value, _, _]| {
                let status = js.get_static(&value, "status")?;
                let detail = js.get_static(&value, "detail")?;
                js.opt_call(&state.input, "errorCode", &[status, detail])
            })?;
        }
        if js.truthy(&js.get_static(&self.input, "observeRequest")?) {
            let state = Rc::clone(self);
            handler(js, callbacks, "requestLog", move |[raw, _, _]| state.request_log(raw))?;
        }
        if js.truthy(&js.opt_get_static(&self.context, "startProviderAttempt")?) {
            let state = Rc::clone(self);
            handler(js, callbacks, "startAttempt", move |[value, signal, _]| {
                state.start_callback(value, signal)
            })?;
        }
        let state = Rc::clone(self);
        handler(js, callbacks, "endAttempt", move |[end, _, _]| {
            state.end_attempt(end)?;
            Ok(js.undefined())
        })
    }

    fn start_callback(self: &Rc<Self>, value: J::Value, signal: J::Value) -> JsResult<J> {
        let state = Rc::clone(self);
        promise(self.js, |scope| async move {
            state.start_attempt(&scope, value, signal).await
        })
    }

    async fn close(self: Rc<Self>, scope: Scope<J>) -> JsResult<J> {
        let js = self.js;
        js.call_static(&self.teardown, "abort", &[stopped(js, &self.display_name)?])?;
        let response = self.response.borrow().clone();
        if js.truthy(&js.get_static(&self.pipeline, "raw")?) && !js.is_undefined(&response) {
            scope
                .wait_result(js.call_static(&self.hooks, "cancelBody", &[response]))
                .await?;
        }
        Ok(js.undefined())
    }

    async fn body(self: Rc<Self>, scope: &Scope<J>, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let body = if let Some(build) = &self.build {
            scope.wait_result(build.encode(self.signal(signal)?)).await?
        } else {
            let function = js.type_of(&js.get_static(&self.input, "body")?) == Type::Function;
            let source = js.get_static(&self.input, "body")?;
            if function {
                let signal = self.signal(signal)?;
                scope.wait_result(js.invoke(&source, &self.input, &[signal])).await?
            } else {
                source
            }
        };
        self.wire.replace(body.clone());
        let encoded = js.get_static(&body, "encoded")?;
        // Fetch uses the original string. Only the UTF-8 length is needed for admission.
        if js.truthy(&js.get_static(&body, "passthrough")?)
            && let Some(bytes) = js.utf8_bytes(&encoded)
        {
            return js.record_static(&[("retainedBytes", js.number(bytes))]);
        }
        js.record_static(&[("encoded", encoded)])
    }

    fn signal(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        fuse(js, &[signal, js.get_static(&self.teardown, "signal")?])
    }

    fn endpoint(&self) -> JsResult<J> {
        let js = self.js;
        let base = js.get_static(&self.connection, "baseUrl")?;
        let path = if let Some(build) = &self.build {
            build.path()?
        } else {
            js.get_static(&self.input, "path")?
        };
        self.endpoint_path(base, path)
    }

    fn endpoint_path(&self, base: J::Value, path: J::Value) -> JsResult<J> {
        let js = self.js;
        let allow = js.get_static(&self.connection, "allowInsecureHttp")?;
        let allow = if js.nullish(&allow) { js.boolean(false) } else { allow };
        let url = super::http_boundary::endpoint(js, [base, path, allow], &self.hooks)?;
        let href = js.get_static(&url, "href")?;
        let origin = js.get_static(&url, "origin")?;
        let result = js.record_static(&[("url", href.clone()), ("origin", origin)])?;
        if self.build.is_none() && !js.is_undefined(&js.get_static(&self.input, "observeRequest")?) {
            let names = js.get_static(&self.connection, "sensitiveQueryParamNames")?;
            let log_url = super::http_boundary::redact_query(js, [href, names], &self.hooks)?;
            js.set_static(&result, "logUrl", &log_url)?;
        }
        Ok(result)
    }

    fn request_log(&self, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        let record = log_record(js, &raw)?;
        let observer = js.get_static(&self.input, "observeRequest")?;
        if js.nullish(&observer) {
            return Ok(js.undefined());
        }
        let body = if js.truthy(&js.get_static(&self.input, "loggedBody")?) {
            js.call_static(&self.input, "loggedBody", &[])?
        } else {
            let wire = self.wire.borrow().clone();
            js.opt_get_static(&wire, "value")?
        };
        js.set_static(&record, "body", &body)?;
        js.invoke(&observer, &self.input, &[record])
    }

    async fn start_attempt(self: Rc<Self>, scope: &Scope<J>, value: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let start = js.opt_get_static(&self.context, "startProviderAttempt")?;
        let invoke = if js.nullish(&start) {
            Ok(js.undefined())
        } else {
            js.invoke(&start, &self.context, &[value, self.signal(signal)?])
        };
        let admitted = scope.wait_result(invoke).await?;
        self.attempt.replace(admitted.clone());
        let terminal = self.terminal.borrow().clone();
        if !js.is_undefined(&terminal) {
            self.end_attempt(terminal)?;
        }
        if js.is_undefined(&admitted) {
            Ok(js.null())
        } else {
            js.record_static(&[("attemptId", js.get_static(&admitted, "attemptId")?)])
        }
    }

    fn end_attempt(&self, end: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        self.terminal.replace(end.clone());
        let attempt = self.attempt.replace(js.undefined());
        if !js.nullish(&attempt) {
            js.call_static(&attempt, "end", &[end])?;
        }
        Ok(())
    }
}
