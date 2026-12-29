//! Publication and teardown share one private JS frame. Drive only exists
//! during a synchronous transition. Neither Rust nor the shared entry keeps
//! a reference to the frame while the promise is pending.
use super::{Flow, Js, JsResult, failure};
use crate::run_engine::settlement::{Decision, terminal};

#[derive(Clone, Copy)]
#[repr(u8)]
enum Stage {
    Publish,
    Heard,
    FailureEnd,
    LeaseEnd,
    LeaseEndFailed,
    Close,
    CloseFailed,
    CloseAfterEndError,
}
const STAGES: [Stage; 8] = [
    Stage::Publish,
    Stage::Heard,
    Stage::FailureEnd,
    Stage::LeaseEnd,
    Stage::LeaseEndFailed,
    Stage::Close,
    Stage::CloseFailed,
    Stage::CloseAfterEndError,
];

struct Drive<J: Js> {
    js: J,
    frame: J::Value,
}

impl<J: Js> Flow<J> {
    pub(super) fn finish_drive(&self, owner: J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [state, effects, signal, success, run] = args else {
            return Err(js.error("TypeError", "Missing session drive"));
        };
        let handles = js.record_static(&[("owner", owner), ("state", state.clone()), ("effects", effects.clone())])?;
        self.settle_drive(&handles, (success, signal), || self.invoke_run(run))
    }

    pub(super) fn invoke_run(&self, run: &J::Value) -> JsResult<J> {
        self.js
            .invoke(run, &self.js.undefined(), &[])
            .or_else(|e| self.js.member_failure(run, "run", e))
    }
    pub(super) fn settle_drive(
        &self,
        handles: &J::Value,
        (success, signal): (&J::Value, &J::Value),
        run: impl FnOnce() -> JsResult<J>,
    ) -> JsResult<J> {
        let js = self.js;
        let resume = js.entry("session.drive.resume", Drive::reaction)?;
        let frame = js.call_static(
            &self.host,
            "driveFrame",
            &[handles.clone(), success.clone(), signal.clone(), resume],
        )?;
        let drive = Drive { js, frame };
        let promise = drive.get("promise")?;
        drive.wait(Stage::Publish, run());
        Ok(promise)
    }
}

impl<J: Js> Drive<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_object_static(&self.frame, key)
    }
    fn put(&self, key: &'static str, v: &J::Value) -> JsResult<J, ()> {
        self.js.set_static(&self.frame, key, v)
    }
    fn host(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get_object_static(&self.get("host")?, key)?, &js.undefined(), args)
    }
    fn complete(&self, result: JsResult<J>) {
        let js = self.js;
        let (key, value) = match result {
            Ok(v) => ("resolve", v),
            Err(e) => match js.caught(e) {
                Ok(v) => ("reject", v),
                Err(_) => return,
            },
        };
        if let Ok(method) = self.get(key) {
            let _ = js.invoke(&method, &js.undefined(), &[value]);
        }
    }
    fn wait(&self, stage: Stage, pending: JsResult<J>) {
        let js = self.js;
        let subscribed = pending.and_then(|p| {
            // A new frame has the first stage already.
            if !matches!(stage, Stage::Publish) {
                self.put("stage", &js.number(f64::from(stage as u8)))?;
            }
            js.observe_promise(p, js.read_slots(&self.frame, ["fulfilled", "rejected"])?)
        });
        if let Err(e) = subscribed {
            self.resume(stage, Err(e));
        }
    }
    fn reaction(js: J, [frame, rejected, value]: [J::Value; 3]) -> JsResult<J> {
        let drive = Self { js, frame };
        let code = js.numeric(&drive.get("stage")?);
        let stage = STAGES
            .into_iter()
            .find(|s| code == Some(f64::from(*s as u8)))
            .ok_or_else(|| js.error("Error", "Invalid drive stage"))?;
        drive.resume(
            stage,
            if js.truthy(&rejected) {
                Err(js.throw(value))
            } else {
                Ok(value)
            },
        );
        Ok(js.undefined())
    }
    fn resume(&self, stage: Stage, result: JsResult<J>) {
        match stage {
            Stage::Publish => self.listen(result),
            Stage::Heard => self.answer(result.and_then(|_| self.get("answer"))),
            Stage::FailureEnd => self.release(result.and_then(|_| self.report_failure())),
            Stage::LeaseEnd | Stage::LeaseEndFailed => self.close(matches!(stage, Stage::LeaseEndFailed), result),
            Stage::Close | Stage::CloseFailed | Stage::CloseAfterEndError => {
                let action = terminal(
                    matches!(stage, Stage::CloseFailed),
                    matches!(stage, Stage::CloseAfterEndError),
                    result.is_err(),
                );
                let answer = match action {
                    Decision::Close => result.or_else(|error| self.cleanup_error(error)),
                    Decision::Release => self.get("saved").and_then(|v| self.cleanup_error(self.js.throw(v))),
                    Decision::Failure => self.get("saved").and_then(|v| Err(self.js.throw(v))),
                    Decision::Answer => self.get("terminal"),
                };
                self.finish(answer);
            }
        }
    }
    /// The consumer of the events can still refuse the answer.
    fn listen(&self, result: JsResult<J>) {
        let js = self.js;
        match (result, self.get("settled")) {
            (Ok(answer), Ok(settled)) if !js.is_undefined(&settled) => self.wait(
                Stage::Heard,
                self.put("answer", &answer)
                    .and_then(|()| js.invoke(&settled, &js.undefined(), &[])),
            ),
            (result, _) => self.answer(result),
        }
    }
    fn answer(&self, result: JsResult<J>) {
        match result.and_then(|v| self.publish(v)) {
            Ok(()) => self.release(Ok(self.js.undefined())),
            Err(e) => self.failure(e),
        }
    }
    fn finish(&self, answer: JsResult<J>) {
        self.complete(self.get("state").and_then(|state| self.retire(state)).and(answer));
    }
    /// Whatever the callbacks of the run left behind hears from its signal that the run is over.
    fn retire(&self, state: J::Value) -> JsResult<J> {
        self.host("retire", &[state, self.js.string("turn event consumer stopped")])
    }
    fn publish(&self, result: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let [response, found, hooked] = js.read_slots(&result, ["response", "failure", "hookAborted"])?;
        let [publish, state, signal] = js.read_slots(&self.frame, ["publish", "state", "signal"])?;
        let terminal = js.invoke(&publish, &js.undefined(), &[response])?;
        if !js.nullish(&found) {
            let errors = js.get_static(&self.get("effects")?, "errors")?;
            return Err(js.throw(failure::error(js, &self.get("host")?, [&found, &terminal, &errors])?));
        }
        if !js.truthy(&hooked) {
            js.set_static(&state, "outcome", &js.get_static(&terminal, "outcome")?)?;
        }
        if js.truthy(&js.get_static(&signal, "aborted")?) {
            let action = js.get_static(&self.get("success")?, "aborted")?;
            let cause = failure::aborted(js, &self.get("host")?, [&result, &signal])?;
            let report = failure::cut_off(js, js.get_static(&terminal, "report")?)?;
            self.put("terminal", &js.record_static(&[("report", report)])?)?;
            self.propagate(&action, js.throw(cause))?;
        }
        Ok(())
    }
    fn cleanup_error(&self, error: J::Error) -> JsResult<J> {
        self.propagate(&self.get("cleanup")?, error)
    }
    fn propagate(&self, action: &J::Value, error: J::Error) -> JsResult<J> {
        let js = self.js;
        if !js.equal(action, &js.string("report")) {
            return Err(error);
        }
        let cause = js.caught(error)?;
        self.report(cause, js.get_static(&self.get("terminal")?, "report")?)
    }
    fn report(&self, cause: J::Value, report: J::Value) -> JsResult<J> {
        let error = failure::reported(self.js, &self.get("host")?, cause, report)?;
        Err(self.js.throw(error))
    }
    fn end(&self, reason: J::Value) -> JsResult<J> {
        self.host("end", &[self.get("owner")?, self.get("state")?, reason])
    }
    fn failure(&self, error: J::Error) {
        match self.failure_action(error) {
            Ok(Some(end)) => self.wait(Stage::FailureEnd, self.end(end)),
            Ok(None) => self.release(self.report_failure()),
            Err(e) => self.release(Err(e)),
        }
    }
    fn failure_action(&self, error: J::Error) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let reason = js.caught(error)?;
        self.put("saved", &reason)?;
        let args = js.array(&[
            js.string("sessionFailure"),
            reason,
            js.get_static(&self.get("host")?, "diagnosticErrorCode")?,
            js.get_static(&self.get("success")?, "caller")?,
            js.boolean(!js.is_undefined(&self.get("terminal")?)),
        ])?;
        let plan = crate::js_glue::diagnostic_error::dispatch(js, &args)?;
        self.put("plan", &plan)?;
        if js.truthy(&js.opt_get_static(&plan, "end")?) {
            return Ok(Some(js.get_static(&plan, "end")?));
        }
        Ok(None)
    }
    fn report_failure(&self) -> JsResult<J> {
        let js = self.js;
        let reason = self.get("saved")?;
        let brand = js.get_static(&self.get("plan")?, "brand")?;
        if js.truthy(&brand) && js.is_instance(&reason, &brand)? && js.has(&reason, "report")? {
            let report = js.get_static(&reason, "report")?;
            return self.report(reason, report);
        }
        Err(js.throw(reason))
    }
    fn release(&self, result: JsResult<J>) {
        let js = self.js;
        let failed = result.is_err();
        if let Err(e) = result
            && let Err(e) = js.caught(e).and_then(|v| self.put("saved", &v))
        {
            return self.finish(Err(e));
        }

        match self.get("success").and_then(|v| js.get_static(&v, "lease")) {
            Ok(v) if js.equal(&v, &js.string("close")) => self.wait(
                if failed { Stage::LeaseEndFailed } else { Stage::LeaseEnd },
                self.end(js.string("close")),
            ),
            Ok(_) => self.close(failed, Ok(js.undefined())),
            Err(e) => self.close(failed, Err(e)),
        }
    }
    fn close(&self, failed: bool, end: JsResult<J>) {
        let js = self.js;
        let stage = match end {
            Ok(_) if failed => Stage::CloseFailed,
            Ok(_) => Stage::Close,
            Err(e) => {
                if let Err(e) = js.caught(e).and_then(|v| self.put("saved", &v)) {
                    return self.finish(Err(e));
                }
                Stage::CloseAfterEndError
            }
        };
        let close = self
            .get("state")
            .and_then(|state| self.host("expireReleaseEffects", &[state]))
            .and_then(|_| js.call_labeled(&self.get("effects")?, ("close", "effects.close"), &[]));
        self.wait(stage, close)
    }
}
