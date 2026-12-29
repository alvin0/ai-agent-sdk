use super::{
    Js, JsResult, Session, Type,
    consumer::{Consumer, Observation},
    default_record, model_overlay,
};
use crate::js_glue::{callback::bind_callback, promise::promise};
use std::rc::Rc;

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
        let state = Rc::clone(self);
        let finish = bind_callback(js, &operation, move |[operation, _, _]| {
            state.finish(&operation)?;
            Ok(js.undefined())
        })?;
        let facts = js.record_static(&[
            ("host", self.host.clone()),
            ("lease", lease),
            ("legacy", legacy.clone()),
            ("output", output),
            (
                "turns",
                js.number(f64::from(crate::run_engine::abort_moment::RUNTIME_DELIVERY)),
            ),
            ("finish", finish),
        ])?;
        let attached = self.hook("connectRun", &[facts])?;
        let [report, result] = js.read_slots(&attached, ["report", "result"])?;
        Ok(Started { legacy, report, result })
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
        let start = || {
            self.assert_open()?;
            let options = self.capture(raw)?;
            let silent = self.js.is_undefined(&self.js.get(&options, "onEvent")?);
            let handle = self.open_stream(session, input, (options.clone(), silent))?;
            Consumer {
                session: self,
                handle: &handle,
                options: &options,
                mode: Observation::Run,
            }
            .run()
        };
        match start() {
            Ok(pending) => Ok(pending),
            Err(error) => crate::js_glue::promise::adopt(self.js, || Err(error)),
        }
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
