//! First pull acquires the turn. Only an acknowledgement of the whole
//! publication advances the engine. A dropped batch takes the abort path.
use super::super::TEARDOWN_MS;
use super::{Js, JsResult, Open};
use crate::js_glue::{
    promise::{Scope, promise},
    settlement,
};

struct Turn<J: Js> {
    host: Open<J>,
    session: J::Value,
    effects: J::Value,
    inline: bool,
    reading: bool,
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
        reading: false,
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
    /// Log the failed hooks of a packet.
    fn leave(&self, packet: &J::Value) -> JsResult<J, ()> {
        let js = self.host.js;
        let failures = js.get_static(packet, "hookFailures")?;
        if !js.is_undefined(&failures) {
            js.call_static(&self.effects, "warnHooks", &[failures])?;
        }
        Ok(())
    }
    fn kind(&self) -> &'static str {
        if self.inline { "agent" } else { "turn" }
    }
    /// The error of a hook that the abort cut off.
    fn stopped(&self) -> JsResult<J, J::Error> {
        let js = self.host.js;
        let reason = js.get_static(&js.get_static(&self.effects, "signal")?, "reason")?;
        Ok(js.throw(js.construct(&self.port("StreamAbortError")?, &[reason])?))
    }
    fn verify(&self, packet: &J::Value, exit: &J::Value) -> JsResult<J, ()> {
        let js = self.host.js;
        self.leave(packet)?;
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
            Some("stopped") => {
                Err(js.throw(js.construct(&self.port("LifecycleHookStop")?, &[js.get_static(exit, "message")?])?))
            }
            Some("rangeError") => Err(js.throw(js.new_instance("RangeError", &[js.get_static(exit, "message")?])?)),
            Some("aborted") if js.truthy(&js.get_static(packet, "hookAborted")?) => Err(self.stopped()?),
            Some("close" | "error" | "aborted") => Ok(()),
            _ => Err(js.error("TypeError", "Unknown turn exit")),
        }
    }

    fn inline_event(&mut self, mut event: J::Value, defer: &mut J::Value) -> JsResult<J> {
        let js = self.host.js;
        let kind = js.get_static(&event, "type")?;
        let event_kind = js.text(&kind);
        // The agent queue allows one in-flight model read before control reaches the consumer.
        *defer = match event_kind.as_deref() {
            Some("step-start") => {
                self.reading = true;
                self.resource("opening")?
            }
            Some("text-delta") if self.reading => js.number(10.0),
            Some("text-delta" | "assistant-message" | "span-end") => js.boolean(true),
            Some("tool-call") => js.number(crate::run_engine::abort_moment::AGENT_CALL),
            Some("step-end") => {
                self.reading = false;
                js.boolean(false)
            }
            _ => js.boolean(false),
        };
        if event_kind.as_deref() == Some("hook-system-message") {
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
    async fn emit(&mut self, scope: &Scope<J>, events: J::Value) -> JsResult<J, bool> {
        let js = self.host.js;
        if js.is_undefined(&events) || !js.truthy(&js.get_static(&events, "length")?) {
            return Ok(true);
        }
        let mut defer = js.boolean(!self.inline);
        let batch = if self.inline {
            let mut batch = Vec::new();
            for event in js.elements(&events)? {
                batch.push(self.inline_event(event, &mut defer)?);
            }
            js.array(&batch)?
        } else {
            let last = js.call_static(&events, "at", &[js.number(-1.)])?;
            defer = match js.text(&js.get_static(&last, "type")?).as_deref() {
                Some("step-start") => js.number(1.),
                Some("text-delta") => js.number(4.),
                _ => defer,
            };
            self.host.call("freezePacket", &[events])?
        };
        let args = [
            batch,
            self.resource("controller")?,
            defer,
            js.string(self.stopped_message()),
        ];
        let ack = scope.wait_result(self.host.call("emit", &args)).await?;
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
            if !self.emit(scope, js.get_static(&packet, "events")?).await? {
                return self.consumer_stopped();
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
    fn consumer_stopped(&self) -> JsResult<J, ()> {
        let js = self.host.js;
        let marks = js.get_static(&self.effects, "marks")?;
        if js.truthy(&js.opt_get_static(&marks, "teardownExpired")?) {
            let cause = js.new_instance("Error", &[js.string(self.stopped_message())])?;
            return Err(self.deaf(self.limit()?, cause)?);
        }
        Ok(())
    }
    fn stopped_message(&self) -> &'static str {
        if self.inline {
            "agent event consumer stopped"
        } else {
            "turn event consumer stopped"
        }
    }
    async fn interrupt(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        let js = self.host.js;
        if !self.finished && !js.truthy(&self.resource("started")?) {
            return Ok(());
        }
        let cause = js.new_instance("Error", &[js.string(self.stopped_message())])?;
        js.call_static(&self.resource("controller")?, "abort", std::slice::from_ref(&cause))?;
        if self.finished {
            return Ok(());
        }
        let stamp = self.host.call("runStamp", &[])?;
        let interrupt = scope
            .wait_result(js.call_static(&self.effects, "interruptedModel", std::slice::from_ref(&stamp)))
            .await?;
        let limit = self.limit()?;
        let meta = js.object()?;
        js.spread(&meta, interrupt.clone())?;
        js.set_static(&meta, "stamp", &stamp)?;
        let work = self.delivery(js.call_static(&self.session, "abort", &[meta])?, false)?;
        // The hooks behind the abort can ignore it too.
        let settled = settlement::wait(js, &js.array(&[work.clone(), limit.clone()])?);
        let settled = js.truthy(&scope.wait_result(settled).await?);
        if settled {
            self.leave(&scope.wait_result(Ok(work)).await?)?;
        }
        if settled && !js.truthy(&js.get_static(&interrupt, "teardownExpired")?) {
            Ok(())
        } else {
            Err(self.deaf(limit, cause)?)
        }
    }
    fn limit(&self) -> JsResult<J> {
        let js = self.host.js;
        let limit = self.host.option("teardownTimeoutMs")?;
        Ok(if js.nullish(&limit) {
            js.number(TEARDOWN_MS)
        } else {
            limit
        })
    }
    fn deaf(&self, limit: J::Value, cause: J::Value) -> JsResult<J, J::Error> {
        let js = self.host.js;
        let text = js.call_static(
            &js.array(&[
                js.string(&format!("{} producer ignored cancellation for more than ", self.kind())),
                limit,
                js.string("ms"),
            ])?,
            "join",
            &[js.string("")],
        )?;
        let error = js.new_instance("Error", &[text, js.record_static(&[("cause", cause)])?])?;
        let code = format!("{}_TEARDOWN_TIMEOUT", self.kind().to_uppercase());
        js.set_static(&error, "code", &js.string(&code))?;
        Ok(js.throw(error))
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
        retain(crate::js_glue::engine_handles::release(js, &self.resource("engine")?))?;
        match first {
            Some(e) => Err(js.throw(e)),
            None => Ok(js.undefined()),
        }
    }
}
