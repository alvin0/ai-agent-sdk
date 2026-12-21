use super::{Decision, Js, JsResult};
use crate::js_glue::callback::callback_with;

impl<J: Js> Decision<J> {
    pub(super) fn cancel_reason(&self, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        let reason = js.get(signal, "reason")?;
        let class = js.get(&js.get(&self.api, "hooks")?, "ModelError")?;
        if js.is_instance(&reason, &class)? {
            Ok(reason)
        } else {
            self.model_error("Decision call aborted", "ABORTED")
        }
    }

    pub(super) fn check_abort(&self, signal: &J::Value) -> JsResult<J, ()> {
        if self.js.truthy(&self.js.opt_get(signal, "aborted")?) {
            return Err(self.js.throw(self.cancel_reason(signal)?));
        }
        Ok(())
    }

    pub(super) fn normalized_signal(&self, source: J::Value) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&source) {
            return js.record(&[("close", js.function(move |_| Ok(js.undefined()))?)]);
        }
        let controller = js.new_instance("AbortController", &[])?;
        let state = js.record(&[("source", source.clone()), ("controller", controller.clone())])?;
        let abort = self.method(&state, |driver, state, _| {
            let js = driver.js;
            let reason = driver.cancel_reason(&js.get(&state, "source")?)?;
            js.call(&js.get(&state, "controller")?, "abort", &[reason])
        })?;
        if js.truthy(&js.get(&source, "aborted")?) {
            js.invoke(&abort, &js.undefined(), &[])?;
        } else {
            js.listen(&source, &abort)?;
        }
        let state = js.record(&[("source", source), ("abort", abort)])?;
        let close = callback_with(js, &state, |js, state, _| {
            js.unlisten(&js.get(&state, "source")?, &js.get(&state, "abort")?)?;
            Ok(js.undefined())
        })?;
        js.record(&[("signal", js.get(&controller, "signal")?), ("close", close)])
    }

    pub(super) fn forward_abort(&self, source: &J::Value, controller: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get(source, "aborted")?) {
            return js.call(controller, "abort", &[js.get(source, "reason")?]);
        }
        let state = js.record(&[("source", source.clone()), ("controller", controller.clone())])?;
        let abort = callback_with(js, &state, |js, state, _| {
            let source = js.get(&state, "source")?;
            js.call(&js.get(&state, "controller")?, "abort", &[js.get(&source, "reason")?])
        })?;
        js.listen(source, &abort)?;
        Ok(js.undefined())
    }
}
