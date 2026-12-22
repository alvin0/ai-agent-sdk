use super::{Js, JsResult, Session, model_overlay};
use crate::js_glue::{
    callback::callback_with,
    promise::{Deferred, promise, settle},
    session::freeze,
};
use std::rc::Rc;

impl<J: Js> Session<J> {
    pub(super) fn inject(&self, session: &J::Value, input: J::Value, team: bool) -> JsResult<J> {
        if !team {
            self.assert_open()?;
        }
        self.js.call(&self.operations()?, "assertActive", &[])?;
        self.assert_owner_active()?;
        self.js.call(session, "inject", &[input])
    }

    pub(super) fn reset(&self, session: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.assert_open()?;
        js.call(&self.operations()?, "assertActive", &[])?;
        self.assert_owner_active()?;
        self.admit("reset", serde_json::json!({"active": self.active.borrow().is_some()}))?;
        js.call(session, "reset", &[])
    }

    pub(super) fn close(&self, session: &J::Value) -> JsResult<J> {
        let js = self.js;
        if let Some(closing) = self.closing.borrow().clone() {
            return Ok(closing);
        }
        let constructor = js.global_value("Promise")?;
        if !js.equal(&js.get(&self.operations()?, "status")?, &js.string("active")) {
            return js.call(&constructor, "resolve", &[]);
        }
        if let Err(error) = self.admit(
            "close",
            serde_json::json!({
                "owned": !js.is_undefined(&self.owner_signal), "active": self.active.borrow().is_some(),
            }),
        ) {
            return js.call(&constructor, "reject", &[js.caught(error)?]);
        }
        let start = js.call(&constructor, "resolve", &[])?;
        let close = callback_with(js, session, |js, session, _| js.call(&session, "close", &[]))?;
        let pending = js.call(&start, "then", &[close])?;
        let release = js.get(&self.hooks, "releaseRuntimeSessionBinding")?;
        let cleanup = callback_with(js, session, move |js, session, _| {
            js.invoke(&release, &js.undefined(), &[session])
        })?;
        let closing = js.call(&pending, "finally", &[cleanup])?;
        self.closing.replace(Some(closing.clone()));
        Ok(closing)
    }

    pub(super) fn close_team(self: &Rc<Self>, session: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.active.borrow().is_none() {
            let ready = js.call_static(&js.global_value("Promise")?, "resolve", &[])?;
            let close = crate::js_glue::callback::bind_callback(js, &session, move |[session, _, _]| {
                js.call_static(&session, "close", &[])
            })?;
            return js.call_static(&ready, "then", &[close]);
        }
        let state = Rc::clone(self);
        promise(js, |scope| async move {
            scope.wait_result(state.when_idle(js.undefined())).await?;
            scope.wait_result(js.call(&session, "close", &[])).await?;
            Ok(js.undefined())
        })
    }

    pub(super) fn when_idle(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let operation = self.active.borrow().clone();
        let Some(waiters) = operation else {
            return js.call(&js.global_value("Promise")?, "resolve", &[]);
        };
        if let Err(error) = self.admit("idle", serde_json::json!({"aborted": self.aborted(&signal)?})) {
            return js.call(&js.global_value("Promise")?, "reject", &[js.caught(error)?]);
        }
        let deferred = Deferred::new(js)?;
        let result = self.waiter(&signal, &waiters, &deferred);
        if let Err(error) = result {
            settle(js, &deferred.resolve, &deferred.reject, Err(error));
        }
        Ok(deferred.promise)
    }

    fn waiter(&self, signal: &J::Value, waiters: &J::Value, deferred: &Deferred<J>) -> JsResult<J, ()> {
        let js = self.js;
        let data = js.record(&[
            ("waiters", waiters.clone()),
            ("resolve", deferred.resolve.clone()),
            ("reject", deferred.reject.clone()),
        ])?;
        let finish = crate::js_glue::callback::callback_with(js, &data, |js, data, args| {
            let waiters = js.get(&data, "waiters")?;
            js.call(&waiters, "delete", &[js.get(&data, "finish")?])?;
            let release = js.get(&data, "release")?;
            // Drop the resource listener's handle before invoking it.
            js.set(&data, "release", &js.undefined())?;
            if !js.is_undefined(&release) {
                js.invoke(&release, &js.undefined(), &[])?;
            }
            let error = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.call(
                &data,
                if js.is_undefined(&error) { "resolve" } else { "reject" },
                &[error],
            )
        })?;
        js.define(&data, "finish", &finish)?;
        if !js.is_undefined(signal) {
            let reason = js.caught(self.fault(
                "Runtime idle wait was aborted",
                "RUNTIME_OPERATION_ABORTED",
                &js.undefined(),
            )?)?;
            let abort = js.bind_private(&finish, &[js.undefined(), reason])?;
            let resources = js.get(&self.host, "resources")?;
            let release = js.call(&resources, "onAbort", &[signal.clone(), abort])?;
            if self.aborted(signal)? {
                return Ok(());
            }
            js.set(&data, "release", &release)?;
        }
        js.call(waiters, "add", &[finish])?;
        Ok(())
    }

    pub(super) fn compact(self: &Rc<Self>, session: J::Value, raw: J::Value) -> JsResult<J> {
        let js = self.js;
        self.assert_open()?;
        let options = self.capture(raw)?;
        let operation = self.begin()?;
        let state = Rc::clone(self);
        let invocation = options.clone();
        let work = callback_with(js, &session, move |js, session, args| {
            let lease = args.first().cloned().unwrap_or_else(|| js.undefined());
            state.compaction(session, &lease, &invocation)
        })?;
        let result = self.operation_options(&options).and_then(|options| {
            js.call(
                &self.operations()?,
                "execute",
                &[js.string("manual-compaction"), options, work],
            )
        });
        let pending = match result {
            Ok(pending) => pending,
            Err(error) => {
                self.finish(&operation)?;
                return Err(error);
            }
        };
        let state = Rc::clone(self);
        let finish = js.function(move |_| {
            state.finish(&operation)?;
            Ok(js.undefined())
        })?;
        js.call(&pending, "finally", &[finish])
    }

    fn compaction(self: &Rc<Self>, session: J::Value, lease: &J::Value, options: &J::Value) -> JsResult<J> {
        let js = self.js;
        let signal = js.get(lease, "signal")?;
        let invocation = js.record(&[("signal", signal.clone())])?;
        model_overlay(js, &invocation, options)?;
        let pending = self.hook("compactRuntimeSession", &[session, invocation]);
        let state = Rc::clone(self);
        promise(js, |scope| async move {
            let outcome = scope.wait_result(pending).await?;
            let previous = js.get(&outcome, "report")?;
            let record = state.hook("createRunTerminalRecord", std::slice::from_ref(&previous))?;
            let observation = js.get(&state.host, "observation")?;
            let terminal = scope
                .wait_result(js.call(&observation, "checkpointTerminal", &[record.clone(), signal]))
                .await?;
            let options = js.record(&[
                ("mode", js.get(&js.get(&state.host, "observation")?, "mode")?),
                (
                    "requiredBoundary",
                    js.get(&js.get(&state.host, "observation")?, "requiredBoundary")?,
                ),
            ])?;
            let report = state.hook(
                "finalizeRuntimeRunReport",
                &[record, js.get(&previous, "delivery")?, terminal, options],
            )?;
            state.compaction_result(&outcome, report)
        })
    }

    fn compaction_result(&self, outcome: &J::Value, report: J::Value) -> JsResult<J> {
        let js = self.js;
        let failure = js.get(outcome, "failure")?;
        if !js.is_undefined(&failure) {
            let last = js.call(&js.get(&report, "errors")?, "at", &[js.number(-1.0)])?;
            let code = js.opt_get(&last, "code")?;
            let code = if js.nullish(&code) {
                self.hook("codeOf", std::slice::from_ref(&failure))?
            } else {
                code
            };
            let error = self.hook("runtimeFailure", &[failure, report, code])?;
            return Err(js.throw(error));
        }
        let result = js.get(outcome, "result")?;
        if js.equal(&result, &js.null()) {
            return Ok(js.null());
        }
        let result =
            crate::js_glue::agent::overlay(js, result, &[("status", js.string("completed")), ("report", report)])?;
        freeze(js, result)
    }
}
