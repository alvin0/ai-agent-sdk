mod publish;
mod pump;
mod read_race;

use super::{Js, JsResult, Tools};
use crate::js_glue::{
    agent::overlay,
    promise::{Deferred, Scope, promise},
};
use read_race::ReadRace;

pub(in crate::js_glue::agent) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let round = Tools {
        js,
        state: js.record(&[("context", js.get(args, "0")?), ("request", js.get(args, "1")?)])?,
        hooks,
    };
    promise(js, move |scope| async move { round.stream_round(&scope).await })
}

impl<J: Js> Tools<J> {
    async fn stream_round(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let runtime = self.hook("requireRustRuntime", &[])?;
        let context = self.get("context")?;
        let options = js.get(&context, "options")?;
        let limits = self.stream_limits(&options)?;
        self.set("limits", &limits)?;
        let signal = js.get(&context, "signal")?;
        self.set("options", &options)?;
        self.set("caller", &signal)?;
        self.set("assembler", &self.construct("BlockAssembler", &[])?)?;
        let owned = js.new_instance("AbortController", &[])?;
        let combined = js.combine_abort_signals(&[signal.clone(), js.get(&owned, "signal")?])?;
        self.set("owned", &owned)?;
        self.set("signal", &combined)?;
        let callbacks = self.stream_callbacks()?;
        let host = self.hook("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let task = js.call(&runtime, "agentRoundTask", &[js.stringify(limits)?])?;
        let run = js.record(&[
            ("signal", signal),
            ("settleAfterAbort", js.boolean(true)),
            ("opaqueErrors", js.boolean(true)),
        ])?;
        scope.wait_result(self.hook("runRustTask", &[task, host, run])).await?;
        let result = js.record(&[
            ("assembler", self.get("assembler")?),
            ("usageRequired", js.boolean(false)),
            ("usageUnavailable", js.boolean(false)),
        ])?;
        js.spread(&result, self.get("recorded")?)?;
        Ok(result)
    }

    fn stream_limits(&self, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let timeout = js.get(options, "modelTimeoutMs")?;
        let timeout = if js.is_undefined(&timeout) || js.equal(&js.get(options, "modelTimeoutMs")?, &js.string("auto"))
        {
            js.undefined()
        } else {
            self.hook(
                "timerMs",
                &[js.get(options, "modelTimeoutMs")?, js.string("modelTimeoutMs")],
            )?
        };
        let idle = self.limit(options, "modelIdleTimeoutMs", ("timerMs", 600_000.0))?;
        let request = self.limit(options, "maxModelRequestBytes", ("positiveSafeInteger", 33_554_432.0))?;
        let response = self.limit(options, "maxModelResponseBytes", ("positiveSafeInteger", 33_554_432.0))?;
        let events = if js.is_undefined(&js.get(options, "maxModelStreamEvents")?) {
            js.undefined()
        } else {
            self.hook(
                "positiveSafeInteger",
                &[
                    js.get(options, "maxModelStreamEvents")?,
                    js.string("maxModelStreamEvents"),
                ],
            )?
        };
        let teardown = self.limit(options, "teardownTimeoutMs", ("positiveFinite", 30_000.0))?;
        js.record(&[
            ("modelTimeoutMs", timeout),
            ("modelIdleTimeoutMs", idle),
            ("maxRequestBytes", request),
            ("maxResponseBytes", response),
            ("maxStreamEvents", events),
            ("teardownTimeoutMs", teardown),
        ])
    }

    fn limit(&self, options: &J::Value, key: &str, (validation, fallback): (&str, f64)) -> JsResult<J> {
        let js = self.js;
        let value = js.get(options, key)?;
        let value = if js.nullish(&value) { js.number(fallback) } else { value };
        self.hook(validation, &[value, js.string(key)])
    }

    fn stream_callbacks(&self) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.new_instance("Map", &[])?;
        for name in [
            "requestSize",
            "openStream",
            "abortStream",
            "abortMessage",
            "finishChunk",
            "closeStream",
        ] {
            js.call(
                &callbacks,
                "set",
                &[js.string(name), self.effect(name, Self::round_effect)?],
            )?;
        }
        let hooks = self.hooks.clone();
        for name in ["idleElapsed", "pumpStream", "recordReport"] {
            let hooks = hooks.clone();
            let callback = js.function(move |[state, value, signal]| {
                let round = Self {
                    js,
                    state,
                    hooks: hooks.clone(),
                };
                round.async_stream_effect(name, (value, signal))
            })?;
            let bound = js.bind_private(&callback, &[js.undefined(), self.state.clone()])?;
            js.call(&callbacks, "set", &[js.string(name), bound])?;
        }
        Ok(callbacks)
    }

    fn async_stream_effect(&self, name: &str, (value, signal): (J::Value, J::Value)) -> JsResult<J> {
        let round = self.clone();
        match name {
            "idleElapsed" => promise(
                self.js,
                move |scope| async move { round.idle_elapsed(&scope, signal).await },
            ),
            "pumpStream" => promise(
                self.js,
                move |scope| async move { round.pump_stream(&scope, signal).await },
            ),
            _ => promise(
                self.js,
                move |scope| async move { round.record_report(&scope, value).await },
            ),
        }
    }

    fn round_effect(&self, name: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "requestSize" => match self.hook("serializedBytes", &[self.get("request")?]) {
                Ok(size) => Ok(size),
                Err(error) => js.record(&[("error", self.hook("messageOf", &[js.caught(error)?])?)]),
            },
            "openStream" => self.open_stream(),
            "abortStream" => js.call(&self.get("owned")?, "abort", &[js.new_instance("Error", &[payload])?]),
            "abortMessage" => {
                let reason = js.get(&self.get("caller")?, "reason")?;
                let reason = if js.nullish(&reason) {
                    js.new_instance("Error", &[js.string("model stream was aborted")])?
                } else {
                    reason
                };
                self.hook("messageOf", &[reason])
            }
            "finishChunk" => js.call(
                &self.get("assembler")?,
                "push",
                &[js.record(&[("type", js.string("finish")), ("reason", payload)])?],
            ),
            "closeStream" => self.close_stream(),
            _ => Err(js.error("TypeError", "Unknown model stream effect")),
        }
    }

    fn open_stream(&self) -> JsResult<J> {
        let js = self.js;
        let options = self.get("options")?;
        let request = overlay(js, self.get("request")?, &[("signal", self.get("signal")?)])?;
        let handle = js.call(
            &js.get(&options, "registry")?,
            "stream",
            &[
                request,
                js.opt_get(&js.get(&options, "accounting")?, "modelInvocation")?,
            ],
        )?;
        self.set("handle", &handle)?;
        let key = js.get(&js.global_value("Symbol")?, "asyncIterator")?;
        let method = js.call(&js.global_value("Reflect")?, "get", &[handle.clone(), key])?;
        self.set("iterator", &js.invoke(&method, &handle, &[])?)?;
        Ok(js.undefined())
    }

    fn close_stream(&self) -> JsResult<J> {
        let js = self.js;
        let iterator = self.get("iterator")?;
        let close = js.get(&iterator, "return")?;
        if js.nullish(&close) {
            return Ok(js.undefined());
        }
        let close = js.call(&close, "bind", &[iterator])?;
        let chained = crate::js_glue::callback::bind_callback(js, &close, move |[close, _, _]| {
            js.invoke(&close, &js.undefined(), &[])
        })?;
        let ready = js.call(&js.global_value("Promise")?, "resolve", &[])?;
        let closed = js.call(&ready, "then", &[chained])?;
        js.call(&closed, "catch", &[js.function(move |_| Ok(js.undefined()))?])
    }

    async fn idle_elapsed(&self, scope: &Scope<J>, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let race = ReadRace::new(
            js,
            signal,
            js.undefined(),
            js.get_static(&self.hooks, "settleModelRead")?,
        )?;
        let result = self.await_idle(scope, &race).await;
        self.set("wakeIdle", &js.undefined())?;
        race.dispose()?;
        result
    }

    async fn await_idle(&self, scope: &Scope<J>, race: &ReadRace<J>) -> JsResult<J> {
        let js = self.js;
        loop {
            let start = self.get("idleSince")?;
            if let Some(start) = js.numeric(&start) {
                let now = js.call(&js.global_value("performance")?, "now", &[])?;
                return Ok(js.number(js.numeric(&now).unwrap_or_default() - start));
            }
            let wake = Deferred::new(js)?;
            self.set("wakeIdle", &wake.resolve)?;
            scope.wait_result(race.next(wake.promise)).await?;
        }
    }

    async fn record_report(&self, scope: &Scope<J>, settled: J::Value) -> JsResult<J> {
        let js = self.js;
        let report = if js.truthy(&settled) {
            scope.wait_result(js.get(&self.get("handle")?, "report")).await?
        } else {
            self.hook("snapshotUnsettledModelCall", &[self.get("iterator")?])?
        };
        if !js.is_undefined(&report) {
            let accounting = js.get(&self.get("options")?, "accounting")?;
            let decision = if js.nullish(&accounting) {
                scope.wait_result(Ok(js.undefined())).await?
            } else {
                let request = overlay(js, self.get("request")?, &[("signal", self.get("caller")?)])?;
                scope
                    .wait_result(js.call(&accounting, "recordModelCall", &[report.clone(), request]))
                    .await?
            };
            let recorded = js.opt_get(&decision, "report")?;
            let report = if js.nullish(&recorded) { report } else { recorded };
            let required = js.opt_get(&decision, "usageRequired")?;
            let unavailable = js.opt_get(&decision, "usageUnavailable")?;
            self.set(
                "recorded",
                &js.record(&[
                    ("modelCallReport", report),
                    (
                        "usageRequired",
                        if js.nullish(&required) {
                            js.boolean(false)
                        } else {
                            required
                        },
                    ),
                    (
                        "usageUnavailable",
                        if js.nullish(&unavailable) {
                            js.boolean(false)
                        } else {
                            unavailable
                        },
                    ),
                ])?,
            )?;
        }
        Ok(js.undefined())
    }
}
