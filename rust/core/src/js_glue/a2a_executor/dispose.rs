use super::{Executor, Js, JsResult, argument, callback_with, from_ref, map_values, text};
use crate::js_glue::{Type, promise::promise};

impl<J: Js> Executor<J> {
    pub(super) fn cancel(&self, id: J::Value, bus: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = self.cancel_running(id, &bus);
        promise(js, |_| async move { result })
    }

    fn cancel_running(&self, id: J::Value, bus: &J::Value) -> JsResult<J> {
        let js = self.js;
        let running = js.call(&self.running, "get", from_ref(&id))?;
        if js.is_undefined(&running) || js.truthy(&js.get(&running, "canceled")?) {
            return Ok(js.undefined());
        }
        let operation = self.operation("cancel")?;
        let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
        let result = (|| {
            let reason = text(js, &[js.string("A2A task '"), id.clone(), js.string("' was canceled")])?;
            self.abort(&running, &js.new_instance("Error", &[reason])?)?;
            self.canceled(&running, bus, id)?;
            self.attempts_outcome(&operation, &attempt, None)
        })();
        if let Err(error) = result {
            let error = js.caught(error)?;
            self.attempts_outcome(&operation, &attempt, Some(&error))?;
            return Err(js.throw(error));
        }
        Ok(js.undefined())
    }

    fn canceled(&self, running: &J::Value, bus: &J::Value, task: J::Value) -> JsResult<J> {
        let js = self.js;
        self.publish_status(
            bus,
            [task, js.get(running, "contextId")?],
            self.helper("status", &[js.string("canceled")])?,
        )
    }

    fn abort(&self, running: &J::Value, reason: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.set(running, "canceled", &js.boolean(true))?;
        js.call(&js.get(running, "controller")?, "abort", from_ref(reason))?;
        Ok(())
    }

    pub(super) fn dispose(&self, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let pending = self.begin_dispose(reason);
        promise(js, |scope| async move {
            scope.wait_result(pending).await?;
            Ok(js.undefined())
        })
    }

    fn begin_dispose(&self, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let reason = if js.is_undefined(&reason) {
            js.new_instance("Error", &[js.string("A2A executor disposed")])?
        } else {
            reason
        };
        let prior = self.state("disposeTask")?;
        if !js.is_undefined(&prior) {
            return Ok(prior);
        }
        let operation = self.operation("dispose")?;
        let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
        self.write("disposed", &js.boolean(true))?;
        for pair in map_values(js, &self.running, "entries")? {
            let running = js.get(&pair, "1")?;
            self.abort(&running, &reason)?;
            let _ = self.canceled(&running, &js.get(&running, "eventBus")?, js.get(&pair, "0")?);
        }
        let settling = self.settle_sessions()?;
        let timeout = self.limit("disposeTimeoutMs")?;
        let message = text(
            js,
            &[
                js.string("A2A executor did not dispose within "),
                timeout.clone(),
                js.string("ms"),
            ],
        )?;
        let pending = self.helper("withTimeout", &[settling, timeout, message])?;
        let report = self.track_dispose(pending, operation, attempt)?;
        self.write("disposeTask", &report)?;
        Ok(report)
    }

    fn settle_sessions(&self) -> JsResult<J> {
        let js = self.js;
        let tail = js.function(move |[session, _, _]| js.get(&session, "tail"))?;
        let mut tails = Vec::new();
        for slot in map_values(js, &self.sessions, "values")? {
            tails.push(js.call(&js.get(&slot, "pending")?, "then", from_ref(&tail))?);
        }
        let settling = js.call(&js.global_value("Promise")?, "allSettled", &[js.array(&tails)?])?;
        let clear = callback_with(js, &self.sessions, |js, sessions, _| js.call(&sessions, "clear", &[]))?;
        js.call(&settling, "then", &[clear])
    }

    fn track_dispose(&self, pending: J::Value, operation: J::Value, attempt: J::Value) -> JsResult<J> {
        let js = self.js;
        let data = js.record(&[
            ("executor", self.state.clone()),
            ("operation", operation),
            ("attempt", attempt),
        ])?;
        let on_success = callback_with(js, &data, |js, data, _| {
            dispose_outcome(js, &data, None)?;
            Ok(js.undefined())
        })?;
        let on_error = callback_with(js, &data, |js, data, args| {
            let error = argument(js, args);
            dispose_outcome(js, &data, Some(&error))?;
            Err(js.throw(error))
        })?;
        let settle = callback_with(js, &self.state, |js, state, _| {
            let executor = Self::new(js, state)?;
            js.call(&executor.sessions, "clear", &[])?;
            js.call(&executor.running, "clear", &[])
        })?;
        let result = js.call(&pending, "then", &[on_success, on_error])?;
        js.call(&result, "finally", &[settle])
    }

    pub(super) fn report_dispose(&self, reason: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state.clone();
        promise(js, |scope| async move {
            let executor = Self::new(js, state)?;
            let prior = executor.state("disposeReport")?;
            if !js.is_undefined(&prior) {
                return executor.helper(
                    "disposeReport",
                    &[js.get(&prior, "status")?, js.boolean(true), js.get(&prior, "error")?],
                );
            }
            let already = js.boolean(!js.is_undefined(&executor.state("disposeTask")?));
            let outcome = scope
                .wait_result(js.call(&executor.state("instance")?, "dispose", &[reason]))
                .await;
            let status = executor.dispose_result(outcome)?;
            let report = executor.helper("disposeReport", &[js.string(status), already])?;
            executor.write("disposeReport", &report)?;
            Ok(report)
        })
    }

    fn dispose_result(&self, outcome: JsResult<J>) -> JsResult<J, &'static str> {
        let js = self.js;
        let Err(error) = outcome else { return Ok("disposed") };
        let error = js.caught(error)?;
        let timed_out = matches!(js.type_of(&error), Type::Function | Type::Object)
            && js.is_instance(&error, &js.get(&self.hooks, "A2ATeardownTimeoutError")?)?;
        Ok(if timed_out { "timed-out" } else { "failed" })
    }
}

fn dispose_outcome<J: Js>(js: J, data: &J::Value, error: Option<&J::Value>) -> JsResult<J> {
    let executor = Executor::new(js, js.get(data, "executor")?)?;
    executor.attempts_outcome(&js.get(data, "operation")?, &js.get(data, "attempt")?, error)
}
