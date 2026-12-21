use super::{Js, JsResult, Wake, abortable, bind_callback, promise};

impl<J: Js> Wake<J> {
    pub(super) fn effect(self, effect: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match effect {
            "pending" => Ok(js.boolean(self.wake()?.pending()?)),
            "requested" => self.wake()?.requested(),
            "waitForStart" => self.wait_start(),
            "waitForIdle" => promise(js, |scope| async move {
                scope
                    .wait_result(js.call(&self.member("session")?, "whenIdle", &[self.get("signal")?]))
                    .await?;
                Ok(js.undefined())
            }),
            "held" => Ok(js.boolean(!js.is_undefined(&self.member("pendingStart")?))),
            "answered" => self.helper("answeredWake", &[self.get("member")?]),
            "recordAnswered" => {
                self.helper("recordAnsweredWake", &[self.get("member")?])?;
                self.consume(value)
            }
            "emitStart" => self.emit("member-run-start", &[]),
            "runPending" => self.run_pending(),
            "running" => js.get(&self.member("session")?, "isRunning"),
            "recordResponse" => {
                let failure = self.helper("recordWakeResponse", &[self.get("member")?, self.get("response")?])?;
                self.set("failure", &failure)?;
                self.consume(value)?;
                Ok(js.boolean(!js.is_undefined(&failure)))
            }
            "emitEnd" => self.emit("member-run-end", &[("response", self.get("response")?)]),
            "emitError" => self.emit(
                "member-run-error",
                &[("error", self.get("failure")?), ("response", self.get("response")?)],
            ),
            "publishTerminal" => {
                let terminal = self.get("terminal")?;
                if js.is_undefined(&terminal) {
                    Ok(terminal)
                } else {
                    self.observe(terminal)
                }
            }
            "recordError" => self.record_error(&value),
            "cancelOne" => self.cancel_one(&value),
            "cancelRemaining" => self.cancel_remaining(value),
            _ => Err(js.error("Error", "Unknown team wake effect")),
        }
    }

    fn consume(&self, through: J::Value) -> JsResult<J> {
        self.wake()?.consume(through)?;
        Ok(self.js.undefined())
    }

    fn wait_start(self) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            let held = self.member("pendingStart")?;
            if js.is_undefined(&held) {
                return Ok(js.boolean(false));
            }
            scope.wait_result(abortable(js, held, &self.get("signal")?)).await?;
            Ok(js.boolean(true))
        })
    }

    fn run_pending(self) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            self.set("terminal", &js.undefined())?;
            let on_event = bind_callback(js, &self.data, move |[data, event, _]| Self { js, data }.event(event))?;
            let options = js.record(&[("signal", self.get("signal")?), ("onEvent", on_event)])?;
            let response = scope
                .wait_result(js.call(&self.member("session")?, "runPending", &[options]))
                .await?;
            self.set("response", &response)?;
            Ok(js.undefined())
        })
    }

    fn event(&self, event: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.equal(&js.get(&event, "type")?, &js.string("agent-end")) {
            self.set("terminal", &event)?;
            return Ok(js.undefined());
        }
        self.observe(event)
    }

    fn record_error(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        let member = self.get("member")?;
        let message = self.helper("errorMessage", &[self.get("thrown")?])?;
        js.set(&member, "error", &message)?;
        let outcome = js.record(&[("kind", js.string("failed")), ("message", js.get(&member, "error")?)])?;
        js.set(&member, "outcome", &outcome)?;
        self.consume(js.get(value, "through")?)?;
        self.emit("member-run-error", &[("error", js.get(&member, "error")?)])
    }

    fn cancel_one(&self, value: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(value, "clearError")?) {
            js.set(&self.get("member")?, "error", &js.undefined())?;
        }
        self.consume(js.get(value, "through")?)?;
        self.emit("member-run-cancelled", &[])
    }

    fn cancel_remaining(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        js.set(&self.get("member")?, "error", &js.undefined())?;
        if self.wake()?.cancel_remaining(js.equal(&value, &js.boolean(true)))? {
            self.emit("member-run-cancelled", &[])?;
        }
        Ok(js.undefined())
    }
}
