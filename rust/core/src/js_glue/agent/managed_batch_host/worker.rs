use super::{Batch, Js, JsResult, bind_callback, promise};
use crate::js_glue::promise::Scope;

pub(super) fn run<J: Js>(js: J, state: J::Value) -> JsResult<J> {
    let batch = Batch { js, state };
    promise(js, |scope| async move {
        let result = match batch.run_worker(&scope).await {
            Ok(result) => Ok(result),
            Err(error) => batch.failure(js.caught(error)?),
        };
        batch.call("host", "drain", &[])?;
        result
    })
}

impl<J: Js> Batch<J> {
    async fn run_worker(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let worker = scope.wait_result(self.call("host", "start", &[])).await?;
        let runtime = self.call("host", "worker", &[self.get("first")?])?;
        js.set(&self.state, "runtime", &runtime)?;
        if js.is_undefined(&runtime) {
            self.publish()?;
        } else {
            let publish = bind_callback(js, &self.state, move |[state, _, _]| Batch { js, state }.publish())?;
            js.call(&js.get(&runtime, "settled")?, "then", &[publish])?;
        }
        let facts = js.record(&[
            ("target", js.get(&worker, "name")?),
            ("status", js.get(&worker, "status")?),
            ("error", js.get(&worker, "error")?),
            ("warnings", js.get(&worker, "warnings")?),
        ])?;
        self.policy("teamManagedBatchView", facts, js.undefined())
    }

    fn publish(&self) -> JsResult<J> {
        let js = self.js;
        let runtime = self.get("runtime")?;
        let evidence = js.opt_get(&runtime, "evidence")?;
        let status = js.opt_get(&evidence, "status")?;
        let cancelled = if js.nullish(&runtime) {
            js.boolean(true)
        } else {
            let signal = js.get(&js.get(&runtime, "controller")?, "signal")?;
            let aborted = js.get(&signal, "aborted")?;
            if js.nullish(&aborted) {
                js.boolean(true)
            } else {
                aborted
            }
        };
        let result = js.opt_get(&evidence, "result")?;
        let usable = (!js.nullish(&result) && js.truthy(&js.call(&js.get(&result, "text")?, "trim", &[])?))
            || !js.is_undefined(&js.opt_get(&js.opt_get(&evidence, "result")?, "structured")?);
        let facts = js.record(&[
            ("status", status),
            ("cancelled", cancelled),
            ("usable", js.boolean(usable)),
        ])?;
        let outcome = self.policy("teamManagedBatchSettlement", facts, js.undefined())?;
        self.call(
            "callbacks",
            "settled",
            &[
                self.get("first")?,
                js.get(&outcome, "status")?,
                js.get(&outcome, "usable")?,
            ],
        )
    }

    fn failure(&self, error: J::Value) -> JsResult<J> {
        let js = self.js;
        let name = self.get("first")?;
        let facts = js.record(&[
            ("target", name.clone()),
            ("cancelled", self.call("host", "cancelled", &[])?),
            ("error", self.call("hooks", "errorMessage", &[error])?),
        ])?;
        let view = self.policy("teamManagedBatchView", facts, js.undefined())?;
        self.call(
            "callbacks",
            "settled",
            &[name, js.get(&view, "status")?, js.boolean(false)],
        )?;
        Ok(view)
    }
}
