use super::{Js, JsResult, Remote, bind_callback, overlay, promise};
use crate::team::linked;

impl<J: Js> Remote<J> {
    pub(super) fn task(&self, task: J::Value) -> JsResult<J> {
        let js = self.js;
        let callbacks = js.new_instance("Map", &[])?;
        for effect in [
            "remote.ready",
            "remote.start",
            "remote.send",
            "remote.oversize",
            "remote.succeeded",
            "remote.finish",
        ] {
            let callback = bind_callback(js, &self.state, move |[state, value, _]| {
                Self { js, state }.effect(effect, value)
            })?;
            js.call(&callbacks, "set", &[js.string(effect), callback])?;
        }
        let host = self.helper("createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        self.helper(
            "runRustTask",
            &[task, host, js.record(&[("opaqueErrors", js.boolean(true))])?],
        )
    }

    fn effect(self, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "remote.ready" => promise(js, |scope| async move {
                scope.wait_result(self.get("previous")).await?;
                self.check_abort()
            }),
            "remote.start" => {
                self.check_abort()?;
                self.emit(linked::START, None)?;
                self.put("started", &js.boolean(true))?;
                Ok(js.undefined())
            }
            "remote.send" => self.send(),
            "remote.oversize" => {
                let message = js.call(
                    &js.string(linked::RESULT_PREFIX),
                    "concat",
                    &[self.option("maxLinkedResultBytes")?, js.string(linked::RESULT_SUFFIX)],
                )?;
                Err(js.throw(js.new_instance("Error", &[message])?))
            }
            "remote.succeeded" => Ok(js.boolean(js.truthy(&js.get(&self.get("result")?, "succeeded")?))),
            _ => self.finish(js.truthy(&value)),
        }
    }

    fn check_abort(&self) -> JsResult<J> {
        self.js.call(&self.get("signal")?, "throwIfAborted", &[])
    }

    fn send(self) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            let transport = self.member("transport")?;
            let request = overlay(js, self.get("input")?, &[("signal", self.get("signal")?)])?;
            let result = scope.wait_result(js.call(&transport, "send", &[request])).await?;
            self.put("result", &result)?;
            self.check_abort()?;
            js.record(&[("bytes", self.helper("byteLength", &[result])?)])
        })
    }

    fn finish(&self, succeeded: bool) -> JsResult<J> {
        let js = self.js;
        let result = self.get("result")?;
        let text = js.get(&result, "text")?;
        let outcome = js.record(&[("kind", js.string(linked::outcome(succeeded))), ("text", text)])?;
        if !succeeded {
            let message = js.get(&result, "state")?;
            let message = if js.nullish(&message) {
                js.string(linked::TASK_FAILED)
            } else {
                message
            };
            js.define(&outcome, "message", &message)?;
        }
        let member = self.get("member")?;
        js.set(&member, "outcome", &outcome)?;
        js.set(&member, "error", &js.undefined())?;
        self.emit(linked::END, None)
    }

    pub(super) fn failed(&self, error: J::Value) -> JsResult<J> {
        let js = self.js;
        if let Some(event) = linked::terminal(js.truthy(&self.get("started")?), false) {
            let member = self.get("member")?;
            let message = self.helper("errorMessage", std::slice::from_ref(&error))?;
            js.set(&member, "error", &message)?;
            let outcome = js.record(&[
                ("kind", js.string(linked::outcome(false))),
                ("message", js.get(&member, "error")?),
            ])?;
            js.set(&member, "outcome", &outcome)?;
            self.emit(event, Some(js.get(&member, "error")?))?;
        }
        Err(js.throw(error))
    }

    fn emit(&self, kind: &str, error: Option<J::Value>) -> JsResult<J> {
        let js = self.js;
        let event = js.record(&[("type", js.string(kind)), ("member", self.member("name")?)])?;
        if let Some(error) = error {
            js.define(&event, "error", &error)?;
        }
        js.call(&self.get("host")?, "emit", &[event])?;
        Ok(js.undefined())
    }
}
