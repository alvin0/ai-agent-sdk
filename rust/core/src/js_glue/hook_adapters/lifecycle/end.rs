use super::{
    Hooks, Js, JsResult,
    session::{Session, emitter},
    signal,
};
use crate::js_glue::{callback::bind_callback, promise::promise};

impl<J: Js> Session<J> {
    pub(super) fn end(&self, reason: J::Value, scope: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        // Without a registry no scope could enqueue work or establish an identity.
        if js.is_undefined(&self.get("registry")?) && js.is_undefined(&self.get("identity")?) {
            if js.text(&reason).as_deref() == Some("close") {
                self.set("closed", js.boolean(true))?;
            }
            return js.call_static(&js.global_value("Promise")?, "resolve", &[self.get("ending")?]);
        }
        let host = self.clone();
        promise(js, |job| async move {
            let state = js.record_static(&[("reason", reason.clone()), ("scope", scope)])?;
            let effect_host = host.clone();
            let effect_state = state.clone();
            host.hooks.policy("hookLifecycleEnd", reason, move |kind, raw| {
                effect_host.end_effect(&effect_state, &js.text(&kind).unwrap_or_default(), raw)
            })?;
            job.wait_result(js.get_static(&state, "result")).await?;
            Ok(js.undefined())
        })
    }

    fn end_effect(&self, state: &J::Value, name: &str, discard: J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        match name {
            "close" => self.set("closed", js.boolean(true)),
            "captureInbox" => {
                js.set_static(state, "inbox", &self.get("inbox")?)?;
                if js.truthy(&discard) {
                    self.set("inbox", self.hooks.api("lifecycleInbox", &[])?)?;
                }
                Ok(js.undefined())
            }
            "takeIdentity" => {
                let identity = self.get("identity")?;
                js.set_static(state, "identity", &identity)?;
                Ok(js.boolean(!js.is_undefined(&identity)))
            }
            "discard" => self
                .hooks
                .api("discardLifecycleInbox", &[js.get_static(state, "inbox")?]),
            "currentEnding" => {
                js.set_static(state, "result", &self.get("ending")?)?;
                Ok(js.undefined())
            }
            "reset" => self.reset(js.truthy(&discard)),
            _ => self.fire_end(state, js.truthy(&discard)),
        }
    }

    fn reset(&self, clear_model: bool) -> JsResult<J> {
        let js = self.hooks.js;
        self.set("identity", js.undefined())?;
        let owner = self.get("owner")?;
        js.set_static(&owner, "source", &js.string("startup"))?;
        self.set("reported", js.new_instance("Set", &[])?)?;
        if clear_model {
            self.hooks.map("models", "delete", &[owner])?;
        }
        Ok(js.undefined())
    }

    fn fire_end(&self, state: &J::Value, discard: bool) -> JsResult<J> {
        let js = self.hooks.js;
        let signal = signal(js)?;
        let inbox = js.get_static(state, "inbox")?;
        let mut scope = js.get_static(state, "scope")?;
        if js.nullish(&scope) {
            let options = js.record_static(&[("emit", emitter(js, js.undefined())?), ("inbox", inbox.clone())])?;
            scope = self.construct_scope(js.get_static(state, "identity")?, signal.clone(), options)?;
        }
        let hooks = Hooks {
            scope,
            ..self.hooks.clone()
        };
        let fired = hooks.fire(
            "SessionEnd",
            js.record_static(&[("reason", js.get_static(state, "reason")?)])?,
            (signal, js.undefined()),
        )?;
        let voided = js.call_static(&fired, "then", &[js.function(move |_| Ok(js.undefined()))?])?;
        let cleanup = if discard {
            let hooks = self.hooks.clone();
            bind_callback(js, &inbox, move |[inbox, _, _]| {
                hooks.api("discardLifecycleInbox", &[inbox])
            })?
        } else {
            js.function(move |_| Ok(js.undefined()))?
        };
        let ending = js.call_static(&voided, "finally", &[cleanup])?;
        self.set("ending", ending.clone())?;
        let result = js.call_static(&ending, "finally", &[self.on_end(&ending)?])?;
        js.set_static(state, "result", &result)?;
        Ok(js.undefined())
    }

    fn on_end(&self, ending: &J::Value) -> JsResult<J> {
        let js = self.hooks.js;
        let data = js.record_static(&[("host", self.state.clone()), ("ending", ending.clone())])?;
        bind_callback(js, &data, move |[state, _, _]| {
            let host = js.get_static(&state, "host")?;
            let ending = js.get_static(&state, "ending")?;
            if js.equal(&js.get_static(&host, "ending")?, &ending) {
                js.set_static(&host, "ending", &js.undefined())?;
                js.opt_call(
                    &js.get_static(&host, "tracker")?,
                    "delete",
                    &[js.get_static(&host, "reference")?],
                )?;
            }
            Ok(js.undefined())
        })
    }
}
