//! Bind only real waits. Readiness, the receipt watermark and event publication are synchronous.
use super::{Js, JsResult, Wake, abortable, bind_callback};
use crate::{js_glue::promise::Scope, team::wake::Port};

pub(super) struct Delivery<J: Js> {
    pub(super) scope: Scope<J>,
    pub(super) wake: Wake<J>,
}

impl<J: Js> Port for Delivery<J> {
    type Error = J::Error;
    type Mark = J::Value;

    fn cancelled(&self) -> JsResult<J, bool> {
        let js = self.wake.js;
        Ok(js.truthy(&js.get(&self.wake.get("signal")?, "aborted")?))
    }

    async fn pending(&self) -> JsResult<J, bool> {
        self.wake.wake()?.pending()
    }

    async fn wait_start(&self) -> JsResult<J, bool> {
        let js = self.wake.js;
        let held = self.wake.member("pendingStart")?;
        if js.is_undefined(&held) {
            return Ok(false);
        }
        self.scope
            .wait_result(abortable(js, held, &self.wake.get("signal")?))
            .await?;
        Ok(true)
    }

    async fn wait_idle(&self) -> JsResult<J, ()> {
        let idle = self
            .wake
            .js
            .call(&self.wake.member("session")?, "whenIdle", &[self.wake.get("signal")?]);
        self.scope.wait_result(idle).await.map(drop)
    }

    async fn held(&self) -> JsResult<J, bool> {
        Ok(!self.wake.js.is_undefined(&self.wake.member("pendingStart")?))
    }

    async fn requested(&self) -> JsResult<J> {
        self.wake.wake()?.requested()
    }

    async fn answered(&self) -> JsResult<J, bool> {
        let answered = self.wake.helper("answeredWake", &[self.wake.get("member")?])?;
        Ok(self.wake.js.truthy(&answered))
    }

    async fn covered(&self, through: J::Value) -> JsResult<J, ()> {
        self.wake.helper("recordAnsweredWake", &[self.wake.get("member")?])?;
        self.wake.wake()?.consume(through)
    }

    async fn start(&self) -> JsResult<J, ()> {
        self.wake.emit("member-run-start", &[]).map(drop)
    }

    async fn run(&self) -> JsResult<J, ()> {
        let w = &self.wake;
        let js = w.js;
        w.set("terminal", &js.undefined())?;
        let on_event = bind_callback(js, &w.data, move |[data, event, _]| Wake { js, data }.event(event))?;
        let options = js.record(&[("signal", w.get("signal")?), ("onEvent", on_event)])?;
        let response = self
            .scope
            .wait_result(js.call(&w.member("session")?, "runPending", &[options]))
            .await?;
        w.set("response", &response)
    }

    async fn running(&self) -> JsResult<J, bool> {
        let js = self.wake.js;
        Ok(js.truthy(&js.get(&self.wake.member("session")?, "isRunning")?))
    }

    async fn record(&self, through: J::Value) -> JsResult<J, bool> {
        let w = &self.wake;
        let failure = w.helper("recordWakeResponse", &[w.get("member")?, w.get("response")?])?;
        w.set("failure", &failure)?;
        w.wake()?.consume(through)?;
        Ok(!w.js.is_undefined(&failure))
    }

    async fn emit(&self, failed: bool) -> JsResult<J, ()> {
        let w = &self.wake;
        let response = ("response", w.get("response")?);
        if failed {
            w.emit("member-run-error", &[("error", w.get("failure")?), response])?;
        } else {
            w.emit("member-run-end", &[response])?;
        }
        Ok(())
    }

    async fn terminal(&self) -> JsResult<J, ()> {
        let terminal = self.wake.get("terminal")?;
        if !self.wake.js.is_undefined(&terminal) {
            self.scope.wait_result(self.wake.observe(terminal)).await?;
        }
        Ok(())
    }

    async fn failed(&self, through: J::Value, error: J::Error) -> JsResult<J, ()> {
        let w = &self.wake;
        let js = w.js;
        let member = w.get("member")?;
        let message = w.helper("errorMessage", &[js.caught(error)?])?;
        js.set(&member, "error", &message)?;
        let outcome = js.record(&[("kind", js.string("failed")), ("message", message.clone())])?;
        js.set(&member, "outcome", &outcome)?;
        w.wake()?.consume(through)?;
        w.emit("member-run-error", &[("error", message)]).map(drop)
    }

    async fn cancel(&self, through: J::Value, clear: bool) -> JsResult<J, ()> {
        let w = &self.wake;
        if clear {
            w.js.set(&w.get("member")?, "error", &w.js.undefined())?;
        }
        w.wake()?.consume(through)?;
        w.emit("member-run-cancelled", &[]).map(drop)
    }

    async fn remaining(&self, reported: bool) -> JsResult<J, ()> {
        let w = &self.wake;
        w.js.set(&w.get("member")?, "error", &w.js.undefined())?;
        if w.wake()?.cancel_remaining(reported)? {
            w.emit("member-run-cancelled", &[])?;
        }
        Ok(())
    }
}
