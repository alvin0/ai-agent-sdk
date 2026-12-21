use super::{Js, JsResult, Team, callback_with, freeze};
use crate::{
    js_glue::promise::{Deferred, promise},
    team::composed_runtime::close_failure,
};

impl<J: Js> Team<J> {
    pub(super) fn close(&self, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        let existing = self.get("closing")?;
        if !js.is_undefined(&existing) {
            return Ok(existing);
        }
        let signal = self.hook("captureCloseSignal", &[raw])?;
        let deferred = Deferred::new(js)?;
        self.set("closing", deferred.promise.clone())?;
        js.call_static(&deferred.promise, "catch", &[self.noop()?])?;
        self.set("closed", js.boolean(true))?;
        if let Err(error) = self.begin_close(signal, &deferred) {
            js.invoke(&deferred.reject, &js.undefined(), &[js.caught(error)?])?;
        }
        Ok(deferred.promise)
    }

    fn begin_close(&self, signal: J::Value, deferred: &Deferred<J>) -> JsResult<J, ()> {
        let js = self.js;
        let err = || js.new_instance("Error", &[js.string("Runtime agent team is closing")]);
        self.call("lifecycle", "abort", &[err()?])?;
        let runs = self.collection("activeRuns", "values")?;
        let sessions = self.collection("sessions", "values")?;
        let dispose = self.call("team", "dispose", &[err()?])?;
        let runs = js.elements(&runs)?;
        let wait_runs = if runs.is_empty() {
            None
        } else {
            Some(self.join(js.array(&runs)?)?)
        };
        let closing = js
            .elements(&sessions)?
            .into_iter()
            .map(|session| js.call_static(&session, "closeForTeam", &[]))
            .collect::<JsResult<J, Vec<_>>>()?;
        let pending = if let Some(wait_runs) = wait_runs {
            vec![dispose, wait_runs, self.join(js.array(&closing)?)?]
        } else {
            std::iter::once(dispose).chain(closing).collect()
        };
        let draining = self.join(js.array(&pending)?)?;
        let draining = js.call_static(&draining, "then", &[self.noop()?])?;
        let clear = callback_with(js, &self.get("sessions")?, |js, sessions, _| {
            js.call_static(&sessions, "clear", &[])
        })?;
        let draining = js.call_static(&draining, "finally", &[clear])?;
        self.set("draining", draining.clone())?;
        js.call(
            &draining,
            "then",
            &[self.callback(|team, _| team.did_close())?, self.noop()?],
        )?;
        let resources = self.field("host", "resources")?;
        let now = js.call(&js.get_static(&resources, "platform")?, "monotonicNow", &[])?;
        let timeout = self.field("hooks", "closeTimeoutMs")?;
        let deadline = js.number(js.numeric(&now).unwrap_or(f64::NAN) + js.numeric(&timeout).unwrap_or(f64::NAN));
        let work = callback_with(js, &draining, |_, draining, _| Ok(draining))?;
        let waiting = self.hook(
            "atDeadline",
            &[resources, deadline, work, js.record_static(&[("caller", signal)])?],
        )?;
        let data = js.array(&[self.state.clone(), deferred.reject.clone()])?;
        let failed = callback_with(js, &data, |js, data, args| {
            let team = Self {
                js,
                state: js.get_static(&data, "0")?,
            };
            team.reject_wait(&js.get_static(&data, "1")?, &team.arg(args, 0))
        })?;
        js.call_static(&waiting, "then", &[deferred.resolve.clone(), failed])?;
        Ok(())
    }

    fn reject_wait(&self, reject: &J::Value, error: &J::Value) -> JsResult<J> {
        let js = self.js;
        let boundary = self.field("hooks", "BoundaryFailure")?;
        let aborted = js.is_instance(error, &boundary)?
            && js.text(&js.get_static(error, "reason")?).as_deref() == Some("aborted");
        let (message, code) = close_failure(aborted);
        js.invoke(reject, &js.undefined(), &[js.caught(self.error(message, code))?])
    }

    fn did_close(&self) -> JsResult<J> {
        let js = self.js;
        let on_closed = self.get("onClosed")?;
        if !js.is_undefined(&on_closed) {
            js.invoke(&on_closed, &js.undefined(), &[self.get("registration")?])?;
        }
        if js.is_undefined(&self.field("options", "onEvent")?) {
            return Ok(js.undefined());
        }
        let event = freeze(
            js,
            js.record_static(&[
                ("type", js.string("team-closed")),
                ("teamId", self.field("team", "id")?),
            ])?,
        )?;
        if let Err(error) = self.emit(event) {
            js.caught(error)?;
        }
        Ok(js.undefined())
    }

    pub(super) fn close_for_runtime(&self, deadline: J::Value) -> JsResult<J> {
        let js = self.js;
        let team = Self {
            js,
            state: self.state.clone(),
        };
        promise(js, |scope| async move {
            let status = match team.wait_for_runtime(deadline) {
                Ok(wait) => scope.wait_result(Ok(wait)).await.map(|_| ()),
                Err(error) => Err(error),
            };
            team.close_report(status)
        })
    }

    fn wait_for_runtime(&self, deadline: J::Value) -> JsResult<J> {
        self.close(self.js.undefined())?;
        let work = self.callback(|team, _| team.get("draining"))?;
        self.hook("atDeadline", &[self.field("host", "resources")?, deadline, work])
    }

    fn close_report(&self, status: JsResult<J, ()>) -> JsResult<J> {
        let js = self.js;
        let report = js.record_static(&[("kind", js.string("agent-team")), ("id", self.field("team", "id")?)])?;
        if let Err(error) = status {
            js.caught(error)?;
            js.set_static(&report, "status", &js.string("timed-out"))?;
            let error = freeze(
                js,
                js.record_static(&[
                    ("code", js.string("CAPABILITY_CLEANUP_TIMEOUT")),
                    ("stage", js.string("team-cleanup")),
                    (
                        "message",
                        js.string("Runtime agent team did not close before the shared deadline"),
                    ),
                ])?,
            )?;
            js.set_static(&report, "error", &error)?;
        } else {
            js.set_static(&report, "status", &js.string("closed"))?;
        }
        freeze(js, report)
    }

    fn collection(&self, key: &'static str, method: &'static str) -> JsResult<J> {
        let js = self.js;
        js.call(&js.global_value("Array")?, "from", &[self.call(key, method, &[])?])
    }

    fn join(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(&js.global_value("Promise")?, "all", &[input])
    }
}
