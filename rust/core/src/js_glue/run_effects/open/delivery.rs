//! First pull acquires the turn. Only an acknowledgement of the whole
//! publication advances the engine. A dropped batch takes the abort path.
use super::{Js, JsResult, Open};
use crate::js_glue::promise::{Scope, promise};

struct Turn<J: Js> {
    host: Open<J>,
    session: J::Value,
    effects: J::Value,
    inline: bool,
    sink: bool,
    finished: bool,
    ended: bool,
    reason: &'static str,
}
pub(super) fn run<J: Js>(host: Open<J>, session: J::Value) -> JsResult<J> {
    let js = host.js;
    let mut turn = Turn {
        effects: js.get_static(&host.resources, "effects")?,
        inline: js.truthy(&host.flag("inline")?),
        sink: js.truthy(&js.get_static(&host.ports, "sink")?),
        host,
        session,
        finished: false,
        ended: false,
        reason: "close",
    };
    promise(js, move |scope| async move {
        let mut failed = None;
        if let Err(e) = turn.drive(&scope).await {
            failed = Some(js.caught(e)?);
            if !js.truthy(&js.get_static(&js.get_static(&turn.effects, "signal")?, "aborted")?) {
                turn.reason = "error";
            }
        }
        if let Err(e) = turn.interrupt(&scope).await {
            let error = js.caught(e)?;
            turn.fail_ledger(&error, &mut failed)?;
        }
        turn.release(&scope, failed).await
    })
}

impl<J: Js> Turn<J> {
    fn fail_ledger(&self, error: &J::Value, failed: &mut Option<J::Value>) -> JsResult<J, ()> {
        let js = self.host.js;
        let ledger = self.resource("ledger")?;
        if !js.is_undefined(&ledger) {
            let aborted = js.get_static(&js.get_static(&self.resource("scope")?, "signal")?, "aborted")?;
            if let Err(second) = js.call_static(&ledger, "fail", &[error.clone(), aborted]) {
                failed.get_or_insert(js.caught(second)?);
            }
        }
        failed.get_or_insert(error.clone());
        Ok(())
    }
    fn resource(&self, key: &'static str) -> JsResult<J> {
        self.host.js.get_static(&self.host.resources, key)
    }
    fn port(&self, key: &'static str) -> JsResult<J> {
        self.host.js.get_static(&self.host.ports, key)
    }
    fn delivery(&self, pending: J::Value, pull: bool) -> JsResult<J> {
        let js = self.host.js;
        self.host.call(
            "executeHost",
            &[js.record_static(&[
                ("kind", js.string("delivery")),
                ("session", self.session.clone()),
                ("effects", self.effects.clone()),
                ("pending", pending),
                ("pull", js.boolean(pull)),
            ])?],
        )
    }
    fn verify(&self, packet: &J::Value, exit: &J::Value) -> JsResult<J, ()> {
        let js = self.host.js;
        js.call_static(
            &self.effects,
            "publishDetached",
            &[js.get_static(packet, "detachedAround")?],
        )?;
        match js.text(&js.get_static(exit, "kind")?).as_deref() {
            Some("rethrow") => {
                let error = js.call_static(
                    &js.global_value("Reflect")?,
                    "get",
                    &[js.get_static(&self.effects, "errors")?, js.get_static(exit, "error")?],
                )?;
                Err(js.throw(error))
            }
            Some("reject" | "typeError") => {
                Err(js.throw(js.new_instance("TypeError", &[js.get_static(exit, "message")?])?))
            }
            Some("rangeError") => Err(js.throw(js.new_instance("RangeError", &[js.get_static(exit, "message")?])?)),
            Some("close" | "error" | "aborted") => Ok(()),
            _ => Err(js.error("TypeError", "Unknown turn exit")),
        }
    }

    fn inline_event(&self, mut event: J::Value) -> JsResult<J> {
        let js = self.host.js;
        if js.equal(&js.get_static(&event, "type")?, &js.string("hook-system-message")) {
            let copy = js.object()?;
            js.spread(&copy, event)?;
            event = copy;
            for key in ["runId", "conversationId"] {
                js.call_static(
                    &js.global_value("Reflect")?,
                    "deleteProperty",
                    &[event.clone(), js.string(key)],
                )?;
            }
            let id = js.get_static(&self.resource("identity")?, "conversationId")?;
            if !js.is_undefined(&id) {
                js.set_static(&event, "conversationId", &id)?;
            }
        }
        self.host.call("deepFreeze", &[event])
    }
    async fn emit(&self, scope: &Scope<J>, events: J::Value) -> JsResult<J, bool> {
        let js = self.host.js;
        if js.is_undefined(&events) || !js.truthy(&js.get_static(&events, "length")?) {
            return Ok(true);
        }
        let batch = if self.inline {
            let mut batch = Vec::new();
            for event in js.elements(&events)? {
                batch.push(self.inline_event(event)?);
            }
            js.array(&batch)?
        } else {
            self.host.call("freezePacket", &[events])?
        };
        let ack = scope.wait_result(self.host.call("emit", &[batch])).await?;
        Ok(js.truthy(&ack))
    }

    async fn packet(&self, scope: &Scope<J>, pending: J::Value) -> JsResult<J> {
        let js = self.host.js;
        if !self.sink {
            return scope.wait_result(self.delivery(pending, true)).await;
        }
        if js.type_of(&js.get_static(&pending, "then")?) == super::Type::Function {
            scope.wait_result(Ok(pending)).await
        } else {
            Ok(pending)
        }
    }
    async fn finish(
        &mut self,
        scope: &Scope<J>,
        (packet, exit): (&J::Value, &J::Value),
        kind: Option<&str>,
    ) -> JsResult<J, ()> {
        self.verify(packet, exit)?;
        if kind == Some("error") {
            self.reason = "error";
        }
        if !self.sink {
            self.end(scope, true).await?;
        }
        Ok(())
    }
    async fn drive(&mut self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.host.js;
        let mut pending = js.call_static(&self.session, "start", &[self.resource("command")?])?;
        loop {
            let packet = self.packet(scope, pending).await?;
            let exit = js.get_static(&packet, "turnExit")?;
            self.finished = !js.is_undefined(&exit) || !js.is_undefined(&js.get_static(&packet, "admissionFailure")?);
            let kind = js.text(&js.opt_get_static(&exit, "kind")?);
            if kind.as_deref() == Some("reject") {
                self.verify(&packet, &exit)?;
            }
            if self.sink && kind.as_deref() == Some("error") {
                self.reason = "error";
            }
            if self.inline
                && kind.as_deref() == Some("aborted")
                && js.truthy(&js.get_static(&self.effects, "abortedBeforeModelDispatch")?)
            {
                let reason = js.get_static(&js.get_static(&self.effects, "signal")?, "reason")?;
                return Err(js.throw(js.construct(&self.port("StreamAbortError")?, &[reason])?));
            }
            if !self.emit(scope, js.get_static(&packet, "events")?).await? {
                return Ok(());
            }
            if js.truthy(&exit) {
                self.finish(scope, (&packet, &exit), kind.as_deref()).await?;
                return Ok(());
            }
            pending = self.host.call(
                "advanceRunSession",
                &[self.session.clone(), packet, self.effects.clone()],
            )?;
        }
    }
    async fn end(&mut self, scope: &Scope<J>, publish: bool) -> JsResult<J, ()> {
        let js = self.host.js;
        let lifecycle = self.resource("lifecycle")?;
        if self.ended || js.is_undefined(&lifecycle) {
            return Ok(());
        }
        self.ended = true;
        let events = js.array(&[])?;
        let push = js.call_static(&js.get_static(&events, "push")?, "bind", std::slice::from_ref(&events))?;
        let pending = self.host.call(
            "endLifecycleEffect",
            &[
                self.resource("engine")?,
                lifecycle,
                js.string(self.reason),
                js.get_static(&self.resource("identity")?, "conversationId")?,
                push,
            ],
        );
        scope.wait_result(pending).await?;
        if publish {
            self.emit(scope, events).await?;
        }
        Ok(())
    }
    async fn interrupt(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.host.js;
        let profile = self.host.call("runProfile", &[])?;
        if self.finished {
            let key = if self.inline { "1" } else { "0" };
            if !js.truthy(&js.get_static(&js.get_static(&profile, "stopOnFinish")?, key)?) {
                return Ok(());
            }
        } else if !js.truthy(&self.resource("started")?) {
            return Ok(());
        }
        let cause = js.new_instance(
            "Error",
            &[js.get_static(&js.get_static(&profile, "errors")?, "stopped")?],
        )?;
        js.call_static(&self.resource("controller")?, "abort", std::slice::from_ref(&cause))?;
        if self.finished {
            return Ok(());
        }
        let stamp = self.host.call("runStamp", &[])?;
        let interrupt = scope
            .wait_result(js.call_static(&self.effects, "interruptedModel", std::slice::from_ref(&stamp)))
            .await?;
        let meta = js.object()?;
        js.spread(&meta, interrupt.clone())?;
        js.set_static(&meta, "stamp", &stamp)?;
        let pending = js.call_static(&self.session, "abort", &[meta])?;
        let packet = scope.wait_result(self.delivery(pending, false)).await?;
        js.call_static(
            &self.effects,
            "publishDetached",
            &[js.get_static(&packet, "detachedAround")?],
        )?;
        if js.truthy(&js.get_static(&interrupt, "teardownExpired")?) {
            let mut limit = self.host.option("teardownTimeoutMs")?;
            if js.nullish(&limit) {
                limit = self.port("defaultTeardownMs")?;
            }
            let text = js.call_static(
                &js.array(&[
                    js.string("turn producer ignored cancellation for more than "),
                    limit,
                    js.string("ms"),
                ])?,
                "join",
                &[js.string("")],
            )?;
            let error = js.new_instance("Error", &[text, js.record_static(&[("cause", cause)])?])?;
            js.set_static(&error, "code", &js.string("TURN_TEARDOWN_TIMEOUT"))?;
            return Err(js.throw(error));
        }
        Ok(())
    }
    async fn release(&mut self, scope: &Scope<J>, mut first: Option<J::Value>) -> JsResult<J> {
        let js = self.host.js;
        let deliver = self.sink && first.is_none();
        let mut retain = |outcome: JsResult<J, ()>| -> JsResult<J, ()> {
            if let Err(e) = outcome {
                first.get_or_insert(js.caught(e)?);
            }
            Ok(())
        };
        retain(js.call_static(&self.resource("scope")?, "dispose", &[]).map(drop))?;
        retain(self.end(scope, deliver).await)?;
        retain(
            scope
                .wait_result(js.call_static(&self.effects, "close", &[]))
                .await
                .map(drop),
        )?;
        let release = self.resource("releaseInput")?;
        if !js.is_undefined(&release) {
            retain(js.invoke(&release, &js.undefined(), &[]).map(drop))?;
        }
        retain(js.opt_call(&self.resource("engine")?, "free", &[]).map(drop))?;
        match first {
            Some(e) => Err(js.throw(e)),
            None => Ok(js.undefined()),
        }
    }
}
