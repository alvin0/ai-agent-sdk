//! Standalone worker completion. Session turns use the engine's hook wave.
use super::{Hooks, Js, JsResult, promise};

impl<J: Js> Hooks<J> {
    pub(super) fn finish_worker(&self, text: J::Value) -> JsResult<J> {
        let hooks = self.clone();
        promise(self.js, |job| async move {
            let js = hooks.js;
            let scope = &hooks.scope;
            if !js.truthy(&js.get_static(scope, "workerStarted")?)
                || js.truthy(&hooks.map("workerStops", "has", std::slice::from_ref(scope))?)
            {
                return Ok(js.undefined());
            }
            let identity = js.get_static(scope, "identity")?;
            let agent = js.get_static(&identity, "agentId")?;
            let kind = js.get_static(&identity, "agentType")?;
            if js.is_undefined(&agent) {
                return Ok(js.undefined());
            }
            hooks.map("workerStops", "add", std::slice::from_ref(scope))?;
            let payload = js.record_static(&[("agentId", agent)])?;
            if !js.is_undefined(&kind) {
                js.define(&payload, "agentType", &kind)?;
            }
            js.define(&payload, "lastAssistantMessage", &text)?;
            js.define(&payload, "stopHookActive", &js.boolean(false))?;
            let current = js.get_static(scope, "signal")?;
            let signal = if js.truthy(&js.get_static(&current, "aborted")?) {
                js.get_static(&js.new_instance("AbortController", &[])?, "signal")?
            } else {
                js.get_static(scope, "signal")?
            };
            job.wait_result(hooks.fire("SubagentStop", payload, (signal, js.undefined())))
                .await?;
            Ok(js.undefined())
        })
    }
}
