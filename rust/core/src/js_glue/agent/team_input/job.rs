use super::{Input, Js, JsResult, bind_callback, promise};
use crate::js_glue::team_signals::{abortable, combine, optional_deadline};

impl<J: Js> Input<J> {
    pub(super) fn start(&self, data: &J::Value, plan: J::Value) -> JsResult<J> {
        let js = self.js;
        let previous = self.map("get", &[js.get(&plan, "previous")?])?;
        let controller = if js.truthy(&js.get(data, "interrupt")?) {
            js.undefined()
        } else {
            js.opt_get(&previous, "controller")?
        };
        let controller = if js.truthy(&controller) {
            controller
        } else {
            js.new_instance("AbortController", &[])?
        };
        let own_signal = js.get(&controller, "signal")?;
        let signal = combine(
            js,
            &[
                own_signal.clone(),
                self.option("signal")?,
                optional_deadline(js, self.option("timeoutMs")?)?,
            ],
        )?;
        for (name, value) in [
            ("previous", previous),
            ("ownSignal", own_signal),
            ("signal", signal),
            ("id", js.get(&plan, "id")?),
            ("input", self.state.clone()),
        ] {
            js.set(data, name, &value)?;
        }
        let callback = bind_callback(js, data, move |[data, plan, _]| {
            let job = Job::new(js, data)?;
            job.run_task(plan)
        })?;
        let callback = js.call(&callback, "bind", &[js.undefined(), plan])?;
        let resolved = js.call(&js.global_value("Promise")?, "resolve", &[])?;
        let settled = js.call(&resolved, "then", &[callback])?;
        let job = js.record(&[("controller", controller), ("settled", settled)])?;
        self.map("set", &[js.get(data, "id")?, job])?;
        Ok(js.undefined())
    }
}

struct Job<J: Js> {
    input: Input<J>,
    data: J::Value,
}

impl<J: Js> Job<J> {
    fn new(js: J, data: J::Value) -> JsResult<J, Self> {
        let input = Input {
            js,
            state: js.get(&data, "input")?,
        };
        Ok(Self { input, data })
    }

    fn read(&self, key: &str) -> JsResult<J> {
        self.input.js.get(&self.data, key)
    }

    fn run_task(&self, plan: J::Value) -> JsResult<J> {
        let js = self.input.js;
        let callbacks = js.object()?;
        for name in [
            "previous",
            "original",
            "cancel",
            "idle",
            "dispatch",
            "publish",
            "fail",
            "aborted",
            "replacement",
            "settle",
            "release",
            "dependents",
            "activity",
            "errorMessage",
        ] {
            let callback = bind_callback(js, &self.data, move |[data, value, _]| {
                Self::new(js, data)?.effect(name, value)
            })?;
            js.set(&callbacks, name, &callback)?;
        }
        let capture = bind_callback(js, &self.data, move |[data, _, error]| {
            js.set(&data, "thrown", &error)?;
            Ok(js.boolean(false))
        })?;
        let options = js.record(&[("captureCallbackError", capture)])?;
        self.input
            .helper("managedTask", &[js.stringify(plan)?, callbacks, options])
    }

    fn effect(self, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.input.js;
        let signal = self.read("signal")?;
        let runtime = self.read("runtime")?;
        let target = self.read("target")?;
        match name {
            "previous" => {
                let previous = self.read("previous")?;
                if js.is_undefined(&previous) {
                    return Ok(previous);
                }
                abortable(js, js.get(&previous, "settled")?, &signal)
            }
            "original" => abortable(js, js.get(&runtime, "settled")?, &signal),
            "cancel" => abortable(js, self.input.team("cancel", &[target])?, &signal),
            "idle" => self.input.team("whenIdle", &[target, signal]),
            "dispatch" => self.dispatch(runtime, target, signal),
            "publish" | "fail" => self.publish([runtime, target, value], name == "fail"),
            "aborted" => {
                let aborted = self.aborted()?;
                Ok(if js.truthy(&aborted) {
                    aborted
                } else {
                    js.get(&self.input.option("signal")?, "aborted")?
                })
            }
            "replacement" => self.replacement(&runtime),
            "settle" => self.settle(runtime, value),
            "release" => {
                let id = self.read("id")?;
                self.input.surface(
                    "input.release",
                    js.record(&[("target", target), ("id", id.clone())])?,
                    js.undefined(),
                )?;
                self.input.map("delete", &[id])?;
                Ok(js.undefined())
            }
            "dependents" => self.input.host("releaseDependents", &[runtime]),
            "activity" => self.input.helper(
                "progressActivity",
                &[
                    self.input.option("team")?,
                    js.record(&[("kind", js.string("settlement")), ("member", target)])?,
                ],
            ),
            "errorMessage" => self.input.helper("errorMessage", &[self.read("thrown")?]),
            _ => Err(js.error("Error", "Unknown worker input task effect")),
        }
    }

    fn aborted(&self) -> JsResult<J> {
        self.input.js.get(&self.read("ownSignal")?, "aborted")
    }

    fn replacement(&self, runtime: &J::Value) -> JsResult<J> {
        let js = self.input.js;
        let closing = js.get(runtime, "closing")?;
        let closing = if js.truthy(&closing) {
            closing
        } else {
            js.get(&self.input.option("signal")?, "aborted")?
        };
        js.record(&[
            ("closing", closing),
            ("aborted", self.aborted()?),
            (
                "pending",
                js.boolean(js.equal(&js.get(runtime, "status")?, &js.string("pending"))),
            ),
        ])
    }

    fn settle(&self, runtime: J::Value, value: J::Value) -> JsResult<J> {
        let js = self.input.js;
        js.set(&runtime, "inputOwnsSettlement", &js.boolean(false))?;
        if !js.nullish(&value) {
            js.set(&runtime, "status", &value)?;
            self.input.helper("recordEvidence", std::slice::from_ref(&runtime))?;
        }
        js.call(&runtime, "markSettled", &[])?;
        Ok(js.undefined())
    }

    fn dispatch(self, runtime: J::Value, target: J::Value, signal: J::Value) -> JsResult<J> {
        let js = self.input.js;
        promise(js, |scope| async move {
            js.call(&signal, "throwIfAborted", &[])?;
            js.set(&runtime, "status", &js.string("running"))?;
            js.set(&runtime, "result", &js.undefined())?;
            js.set(&runtime, "error", &js.undefined())?;
            let request = js.record(&[
                ("from", self.read("from")?),
                ("target", target.clone()),
                ("message", self.read("message")?),
                ("delivery", js.string("quiet")),
                ("signal", signal.clone()),
            ])?;
            let delivery = self.input.team("sendMessage", &[request])?;
            let running = self.input.host("run", &[runtime.clone(), signal.clone()])?;
            let all = js.call(&js.global_value("Promise")?, "all", &[js.array(&[delivery, running])?])?;
            let resolved = scope.wait_result(abortable(js, all, &signal)).await?;
            let response = js.get(&resolved, "1")?;
            js.set(&self.data, "response", &response)?;
            js.call(&signal, "throwIfAborted", &[])?;
            let session = js.get(&runtime, "session")?;
            js.record(&[
                ("worker", target),
                ("agentId", js.get(&js.get(&session, "definition")?, "id")?),
                ("conversationId", js.get(&session, "conversationId")?),
                ("text", js.get(&response, "text")?),
                ("structured", js.get(&js.get(&response, "outcome")?, "completion")?),
                (
                    "failure",
                    self.input.helper("failureOf", &[response, js.boolean(false)])?,
                ),
            ])
        })
    }

    fn publish(self, [runtime, target, value]: [J::Value; 3], failed: bool) -> JsResult<J> {
        let js = self.input.js;
        promise(js, |scope| async move {
            let status = js.get(&value, "status")?;
            let error = js.get(&value, "error")?;
            let result = js.get(&value, "result")?;
            let summary = js.get(&value, "summary")?;
            let outcome = js.get(&value, "outcome")?;
            if failed && let Err(error) = self.input.team("recordOutcome", &[target.clone(), outcome.clone()]) {
                js.caught(error)?;
            }
            js.set(&runtime, "status", &status)?;
            js.set(
                &runtime,
                "error",
                &if js.nullish(&error) { js.undefined() } else { error },
            )?;
            js.set(&runtime, "result", &result)?;
            self.input.helper("recordEvidence", std::slice::from_ref(&runtime))?;
            if !failed {
                let report = js.get(&self.read("response")?, "report")?;
                self.input.team("recordOutcome", &[target, outcome.clone(), report])?;
            }
            scope
                .wait_result(self.input.host("report", &[runtime, summary, outcome]))
                .await?;
            Ok(js.undefined())
        })
    }
}
