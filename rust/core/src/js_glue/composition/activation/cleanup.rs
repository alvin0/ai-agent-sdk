use super::{Activation, asynchronous, close_row, freeze, freeze_report, from_host, policy, to_host};
use crate::js_glue::{Js, JsResult};
use serde_json::{Value, json};

impl<J: Js> Activation<J> {
    pub(super) fn install(&self, register: J::Value) -> JsResult<J> {
        let js = self.js;
        let installed = self.input("installed")?;
        let provider = self.input("provider")?;
        let embedding = self.embedding()?;
        let signal = self.options("signal")?;
        let deadlines = self.options("deadlines")?;
        let result = (|| {
            self.check_abort(&signal)?;
            let startup = js.opt_get(&deadlines, "startup")?;
            if !js.is_undefined(&startup) && self.expired(&startup)? {
                self.set("failureCode", js.string("CAPABILITY_STARTUP_TIMEOUT"))?;
                return Err(js.error("Error", "Provider startup deadline exhausted"));
            }
            let dispose = js.invoke(&register, &js.undefined(), &[])?;
            self.phase("commit")?;
            let context = js.record(&[("state", self.state.clone()), ("dispose", dispose)])?;
            let close = crate::js_glue::callback::bind_callback(js, &context, move |[context, deadline, _]| {
                let owner = Self {
                    js,
                    state: js.get(&context, "state")?,
                };
                owner.close_installation(&context, deadline, embedding)
            })?;
            let registration = freeze(js, js.record(&[("id", js.get(&provider, "id")?), ("close", close)])?)?;
            js.call(&installed, "push", &[registration])?;
            self.check_abort(&signal)
        })();
        match result {
            Ok(value) => Ok(value),
            Err(error) => self.install_failure(&installed, (&signal, &deadlines), error),
        }
    }

    fn close_installation(&self, context: &J::Value, deadline: J::Value, embedding: bool) -> JsResult<J> {
        let js = self.js;
        let existing = js.get(context, "report")?;
        if !js.is_undefined(&existing) {
            return Ok(existing);
        }
        self.set("cleanupDeadline", deadline)?;
        let report = if embedding {
            self.finish_cleanup()?
        } else {
            self.dispose_generation(context)?
        };
        js.set(context, "report", &report)?;
        Ok(report)
    }

    fn dispose_generation(&self, context: &J::Value) -> JsResult<J> {
        let js = self.js;
        let report = close_row(js, self.get("id")?, js.undefined())?;
        js.set(context, "report", &report)?;
        let dispose = js.get(context, "dispose")?;
        if js.nullish(&dispose) {
            return Ok(report);
        }
        let Err(error) = js.invoke(&dispose, &js.undefined(), &[]) else {
            return Ok(report);
        };
        js.caught(error)?;
        let cleanup = self.get("cleanupReport")?;
        if js.nullish(&cleanup) {
            close_row(js, self.get("id")?, js.string("CAPABILITY_CLEANUP_FAILED"))
        } else {
            Ok(cleanup)
        }
    }

    fn install_failure(
        &self,
        installed: &J::Value,
        (signal, deadlines): (&J::Value, &J::Value),
        error: J::Error,
    ) -> JsResult<J> {
        let js = self.js;
        let error = js.caught(error)?;
        let input = json!({"id": from_host(js, self.get("id")?)?, "code": from_host(js, self.get("failureCode")?)?});
        let mut deadline = js.undefined();
        let failure = policy(js, "activationFailure", input, |effect, data| match effect {
            "wasAborted" => Ok(json!(self.was_aborted(signal)?)),
            "logFailure" => self.fail_operation(&error, data == true),
            "currentCleanup" => from_host(js, self.get("cleanupReport")?),
            "beginRollback" => {
                deadline = js.opt_call(deadlines, "rollback", &[])?;
                from_host(js, js.get(installed, "length")?)
            }
            _ => {
                let registration = self.indexed(installed, &data)?;
                from_host(js, js.call(&registration, "close", &[deadline.clone()])?)
            }
        })?;
        self.release_phase()?;
        Err(js.throw(js.construct(&self.hook("AgentRuntimeConstructionError")?, &[to_host(js, &failure)?])?))
    }

    fn was_aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let previous = self.get("failureWasAbort")?;
        if js.nullish(&previous) {
            self.aborted(signal)
        } else {
            Ok(js.truthy(&previous))
        }
    }

    pub(super) fn finish_cleanup(&self) -> JsResult<J> {
        let js = self.js;
        let embedding = self.embedding()?;
        let signal = self.options("signal")?;
        let deadlines = self.options("deadlines")?;
        let input = json!({"id": from_host(js, self.get("id")?)?, "embedding": embedding});
        let result = policy(js, "cleanup", input, |effect, payload| {
            match effect {
                "beginCleanup" => return from_host(js, self.phase("beginCleanup")?),
                "currentCleanup" => return from_host(js, self.get("cleanupReport")?),
                "rememberAbort" => self.set_default("failureWasAbort", || Ok(js.boolean(self.aborted(&signal)?)))?,
                "rollbackDeadline" => {
                    self.set_default("cleanupDeadline", || js.opt_call(&deadlines, "rollback", &[]))?
                }
                "expired" => return self.cleanup_expired(),
                "releasePhase" => self.release_phase()?,
                "cleanupCount" => return from_host(js, js.get(&self.get("registrations")?, "length")?),
                "releaseRoute" => {
                    let row = self.indexed(&self.get("registrations")?, &payload)?;
                    self.release_active(&row)?;
                }
                "hasCleanup" => return Ok(json!(!js.is_undefined(&self.get("cleanup")?))),
                _ => return self.invoke_cleanup(),
            }
            Ok(Value::Null)
        })?;
        let report = freeze_report(js, to_host(js, &result)?)?;
        self.set("cleanupReport", report.clone())?;
        Ok(report)
    }

    fn cleanup_expired(&self) -> JsResult<J, Value> {
        let deadline = self.get("cleanupDeadline")?;
        Ok(json!(!self.js.is_undefined(&deadline) && self.expired(&deadline)?))
    }

    fn invoke_cleanup(&self) -> JsResult<J, Value> {
        let js = self.js;
        let cleanup = self.get("cleanup")?;
        let pending = !js.is_undefined(&cleanup) && asynchronous(js, &js.invoke(&cleanup, &self.get("owner")?, &[])?)?;
        Ok(json!(pending))
    }

    fn set_default(&self, key: &str, read: impl FnOnce() -> JsResult<J>) -> JsResult<J, ()> {
        if self.js.nullish(&self.get(key)?) {
            self.set(key, read()?)?;
        }
        Ok(())
    }

    fn expired(&self, deadline: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let now = js.numeric(&js.call(deadline, "now", &[])?).unwrap_or(f64::NAN);
        let at = js.numeric(&js.get(deadline, "at")?).unwrap_or(f64::NAN);
        Ok(now >= at)
    }

    fn release_phase(&self) -> JsResult<J, ()> {
        self.phase("free")?;
        self.set("phase", self.js.undefined())
    }

    fn release_active(&self, row: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.truthy(&js.get(row, "active")?) {
            js.set(row, "active", &js.boolean(false))?;
            if let Err(error) = js.call(row, "handle", &[]) {
                js.caught(error)?;
            }
        }
        Ok(())
    }
}
