use super::{
    Js, JsResult, Session, Type,
    consumer::{Consumer, Observation},
    default_record, model_overlay,
};
use crate::js_glue::{callback::bind_callback, promise::promise, session::bound};
use std::{cell::RefCell, rc::Rc};

struct Started<J: Js> {
    legacy: J::Value,
    report: J::Value,
    result: J::Value,
}

struct LegacyInvocation<'a, J: Js> {
    input: J::Value,
    silent: bool,
    options: &'a J::Value,
    output: &'a J::Value,
}

impl<J: Js> Session<J> {
    pub(super) fn stream(self: &Rc<Self>, session: J::Value, input: J::Value, options: J::Value) -> JsResult<J> {
        self.open_stream(session, input, (options, false))
    }

    fn open_stream(
        self: &Rc<Self>,
        session: J::Value,
        input: J::Value,
        (options, silent): (J::Value, bool),
    ) -> JsResult<J> {
        let js = self.js;
        self.assert_open()?;
        let input = match js.type_of(&input) {
            Type::String => input,
            Type::Object if js.equal(&js.get(&input, "role")?, &js.string("user")) => {
                self.hook("freezeMessage", &[input])?
            }
            _ => return Err(js.error("TypeError", "Runtime input must be text or a user message")),
        };
        let options = self.capture(options)?;
        let started = self.start(session, (input, silent), &options)?;
        self.handle(started, &options)
    }

    fn start(
        self: &Rc<Self>,
        session: J::Value,
        (input, silent): (J::Value, bool),
        options: &J::Value,
    ) -> JsResult<J, Started<J>> {
        let js = self.js;
        let operation = self.begin()?;
        let lease = match self
            .operation_options(options)
            .and_then(|options| js.call(&self.operations()?, "acquire", &[js.string("agent-run"), options]))
        {
            Ok(lease) => lease,
            Err(error) => {
                self.finish(&operation)?;
                return Err(error);
            }
        };
        let output = js.object()?;
        let invocation = LegacyInvocation {
            input,
            silent,
            options,
            output: &output,
        };
        let legacy = match self.open_legacy(session, invocation, &lease) {
            Ok(legacy) => legacy,
            Err(error) => {
                js.call(&lease, "settle", &[])?;
                self.finish(&operation)?;
                return Err(error);
            }
        };
        self.connect((operation, lease), legacy, output)
    }

    fn open_legacy(
        &self,
        session: J::Value,
        LegacyInvocation {
            input,
            silent,
            options,
            output,
        }: LegacyInvocation<'_, J>,
        lease: &J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        let invocation = js.record_static(&[("signal", js.get(lease, "signal")?)])?;
        model_overlay(js, &invocation, options)?;
        if js.is_undefined(&input) {
            return self.hook("streamPendingRuntimeSession", &[session, invocation]);
        }
        let structured = js.get(options, "structuredOutput")?;
        if !js.is_undefined(&structured) {
            self.structured(&invocation, &structured, output)?;
        }
        for key in ["imagePolicy", "documentPolicy"] {
            let value = js.get(options, key)?;
            if !js.is_undefined(&value) {
                js.define(&invocation, key, &js.get(options, key)?)?;
            }
        }
        if silent {
            let descriptor = js.record_static(&[("value", js.boolean(true))])?;
            js.call_static(
                &js.global_value("Object")?,
                "defineProperty",
                &[invocation.clone(), js.string("silentRuntimeRun"), descriptor],
            )?;
        }
        self.hook(
            "streamRuntimeSession",
            &[session, input, invocation, js.get(options, "additionalInstructions")?],
        )
    }

    fn structured(&self, invocation: &J::Value, structured: &J::Value, output: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let format = js.record_static(&[
            ("type", js.string("json_schema")),
            ("name", js.get(structured, "name")?),
            ("schema", js.get(&js.get(structured, "schema")?, "jsonSchema")?),
        ])?;
        js.set_static(invocation, "outputFormat", &format)?;
        let captures = js.record_static(&[
            ("schema", js.get(structured, "schema")?),
            ("isJson", js.get_object_static(&self.hooks, "isJsonValue")?),
            ("detach", js.get_object_static(&self.hooks, "detachedFrozen")?),
            ("output", output.clone()),
        ])?;
        let validate = bind_callback(js, &captures, move |[captures, value, _]| {
            let parsed = js.call(&js.get(&captures, "schema")?, "parse", &[value])?;
            let is_json = js.get(&captures, "isJson")?;
            if !js.truthy(&js.invoke(&is_json, &js.undefined(), std::slice::from_ref(&parsed))?) {
                return Err(js.error(
                    "TypeError",
                    "structured output parser must return lossless JSON synchronously",
                ));
            }
            let detach = js.get(&captures, "detach")?;
            let detached = js.invoke(&detach, &js.undefined(), &[parsed])?;
            js.set_static(&js.get(&captures, "output")?, "value", &detached)?;
            Ok(js.undefined())
        })?;
        js.set_static(invocation, "validateOutput", &validate)
    }

    fn connect(
        self: &Rc<Self>,
        (operation, lease): (J::Value, J::Value),
        legacy: J::Value,
        output: J::Value,
    ) -> JsResult<J, Started<J>> {
        let js = self.js;
        let signal = js.get(&lease, "signal")?;
        let abort = self.abort_listener(&legacy, &signal)?;
        let sealed = js.get(&lease, "whenSealed")?;
        let sealing = js.call(&sealed, "then", &[bound(js, &legacy, "seal", &[])?])?;
        let ignore = js.function(move |_| Ok(js.undefined()))?;
        js.call(&sealing, "catch", std::slice::from_ref(&ignore))?;
        let report = self.hook(
            "runtimeReport",
            &[
                self.host.clone(),
                js.get(&legacy, "report")?,
                js.get(&legacy, "toolSourceSnapshots")?,
                signal.clone(),
            ],
        )?;
        let output = bind_callback(js, &output, move |[output, _, _]| js.get(&output, "value"))?;
        let internal_result = self.hook("runtimeResult", &[js.get(&legacy, "result")?, report.clone(), output])?;
        let promise_class = js.global_value("Promise")?;
        let events = js.call(
            &promise_class,
            "race",
            &[js.array(&[js.get(&legacy, "eventsSettled")?, sealed])?],
        )?;
        let pending = js.call(
            &promise_class,
            "allSettled",
            &[js.array(&[events, internal_result.clone(), report.clone()])?],
        )?;
        let active = RefCell::new(Some((Rc::clone(self), operation, lease, signal, abort)));
        let release = js.function(move |_| {
            let Some((state, operation, lease, signal, abort)) = active.take() else {
                return Ok(js.undefined());
            };
            js.unlisten(&signal, &abort)?;
            js.call(&lease, "settle", &[])?;
            state.finish(&operation)?;
            Ok(js.undefined())
        })?;
        // The final usage event belongs to the lease until the runtime iterator returns it.
        let mut delivered = pending;
        for _ in 0..crate::run_engine::abort_moment::RUNTIME_DELIVERY {
            delivered = js.call_static(&delivered, "then", &[])?;
        }
        let released = js.call_static(&delivered, "then", &[release])?;
        let value = bind_callback(js, &internal_result, |[result, _, _]| Ok(result))?;
        let result = js.call(&released, "then", &[value])?;
        js.call(&result, "catch", std::slice::from_ref(&ignore))?;
        js.call(&report, "catch", &[ignore])?;
        Ok(Started { legacy, report, result })
    }

    fn abort_listener(&self, legacy: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let abort = bound(js, legacy, "abort", &[])?;
        let captures = js.record_static(&[
            ("signal", signal.clone()),
            ("diagnostic", js.get_object_static(&self.hooks, "diagnosticCause")?),
            ("abort", abort),
        ])?;
        let callback = bind_callback(js, &captures, move |[captures, _, _]| {
            let reason = js.get(&js.get(&captures, "signal")?, "reason")?;
            let diagnostic = js.get(&captures, "diagnostic")?;
            let cause = js.invoke(&diagnostic, &js.undefined(), &[reason])?;
            js.invoke(&js.get(&captures, "abort")?, &js.undefined(), &[cause])
        })?;
        js.listen(signal, &callback)?;
        if self.aborted(signal)? {
            js.invoke(&callback, &js.undefined(), &[])?;
        }
        Ok(callback)
    }

    fn handle(&self, started: Started<J>, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let trace = js.equal(&js.get(options, "includeTraceEvents")?, &js.boolean(true));
        let config = js.record_static(&[
            ("nativeProvider", self.native_provider.clone()),
            ("includeTraceEvents", js.boolean(trace)),
        ])?;
        self.hook(
            "runtimeHandle",
            &[started.legacy, started.report, started.result, config],
        )
    }

    pub(super) fn run(self: &Rc<Self>, session: J::Value, input: J::Value, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(self);
        promise(js, |scope| async move {
            state.assert_open()?;
            let options = state.capture(raw)?;
            let silent = js.is_undefined(&js.get(&options, "onEvent")?);
            let handle = state.open_stream(session, input, (options.clone(), silent))?;
            let observed = Consumer {
                session: &state,
                handle: &handle,
                options: &options,
                mode: Observation::Run,
            }
            .consume(&scope)
            .await;
            state.reject_observer_failure(observed)?;
            scope.wait_result(js.get(&handle, "result")).await
        })
    }

    fn reject_observer_failure(&self, result: JsResult<J, ()>) -> JsResult<J, ()> {
        let Err(error) = result else { return Ok(()) };
        let js = self.js;
        let error = js.caught(error)?;
        let code = self.hook("codeOf", std::slice::from_ref(&error))?;
        if js.equal(&code, &js.string(Observation::FAILURE)) {
            return Err(js.throw(error));
        }
        Ok(())
    }

    pub(super) fn run_pending(self: &Rc<Self>, session: J::Value, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(self);
        promise(js, |scope| async move {
            state.assert_open()?;
            let options = state.capture(raw)?;
            let started = state.start(session, (js.undefined(), false), &options)?;
            let handle = state.handle(started, &options)?;
            let result = js.get(&handle, "result")?;
            Consumer {
                session: &state,
                handle: &handle,
                options: &options,
                mode: Observation::Pending,
            }
            .pending(&scope, result)
            .await
        })
    }

    pub(super) fn run_pending_team(self: &Rc<Self>, session: J::Value, invocation: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = Rc::clone(self);
        promise(js, |scope| async move {
            let invocation = default_record(js, invocation)?;
            let signal = js.get(&invocation, "signal")?;
            let options = if js.is_undefined(&signal) {
                js.object()?
            } else {
                js.record_static(&[("signal", signal)])?
            };
            let started = state.start(session, (js.undefined(), false), &options)?;
            Consumer {
                session: &state,
                handle: &started.legacy,
                options: &invocation,
                mode: Observation::Team,
            }
            .pending(&scope, started.result)
            .await
        })
    }
}
