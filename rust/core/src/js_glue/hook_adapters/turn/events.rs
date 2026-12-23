//! Hooks that follow a published run event.
use super::{Hooks, Js, JsResult, Scope, is, promise};

impl<J: Js> Hooks<J> {
    async fn finish_worker(&self, job: &Scope<J>, text: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get_static(&self.scope, "workerStarted")?)
            && !js.truthy(&self.map("workerStops", "has", std::slice::from_ref(&self.scope))?)
        {
            let active = self.map("continuedWorkers", "has", std::slice::from_ref(&self.scope))?;
            self.worker_stop(job, (text, active, js.undefined())).await?;
        }
        Ok(js.undefined())
    }

    pub(in crate::js_glue::hook_adapters) fn notify(&self, finish: bool, input: J::Value) -> JsResult<J> {
        let hooks = self.clone();
        promise(self.js, |job| async move {
            if finish {
                hooks.finish_worker(&job, input).await
            } else {
                hooks.notify_event(&job, &input).await
            }
        })
    }

    async fn notify_event(&self, job: &Scope<J>, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let end = is(js, event, "type", "turn-end")?;
        if end {
            self.finish_worker(job, js.get_static(&js.get_static(event, "outcome")?, "text")?)
                .await?;
        }
        if js.truthy(&js.get_static(&js.get_static(&self.scope, "signal")?, "aborted")?)
            || !end && !is(js, event, "type", "user-input-request")?
        {
            return Ok(js.undefined());
        }
        let reason = if end {
            js.get_static(&js.get_static(event, "outcome")?, "reason")?
        } else {
            js.undefined()
        };
        let input = js.record_static(&[
            ("type", js.get_static(event, "type")?),
            ("reason", js.opt_get_static(&reason, "kind")?),
        ])?;
        if is(js, &reason, "kind", "budget-exhausted")? {
            js.define(&input, "budget", &js.get_static(&reason, "budget")?)?;
        }
        let output = self.api("agentPolicy", &[js.string("hookNotifications"), input])?;
        if is(js, &output, "event", "Notification")? {
            job.wait_result(self.fire(
                "Notification",
                js.get_static(&output, "payload")?,
                (js.undefined(), js.undefined()),
            ))
            .await?;
        }
        if is(js, &output, "event", "StopFailure")? && is(js, &reason, "kind", "error")? {
            let payload = js.record_static(&[
                ("reason", reason.clone()),
                ("error", js.get_static(&reason, "failure")?),
            ])?;
            job.wait_result(self.fire("StopFailure", payload, (js.undefined(), js.undefined())))
                .await?;
        }
        self.assert_running()
    }
}
