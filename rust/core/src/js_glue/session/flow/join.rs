//! Lead join. Each of run, drive and finish is a separate promise because
//! consumers observe the corresponding await boundaries.
use super::{Flow, Js, JsResult};
use crate::js_glue::promise::{Scope, promise};
use std::slice::from_ref;

#[derive(Clone)]
struct Join<J: Js> {
    js: J,
    host: J::Value,
    state: J::Value,
    engine: J::Value,
    lead: J::Value,
    sinks: J::Value,
}
impl<J: Js> Flow<J> {
    pub(super) fn synthesis(&self, engine: J::Value, lead: J::Value, sinks: J::Value) -> JsResult<J> {
        let state = self
            .js
            .record_static(&[("engine", engine), ("lead", lead), ("sinks", sinks)])?;
        self.h("methods", &[self.bind(&state, Self::join_action)?])
    }
    fn join_action(&self, state: &J::Value, a: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [kind, arg @ ..] = a else {
            return Err(js.error("TypeError", "Expected join operation"));
        };
        if js.equal(kind, &js.string("pending")) {
            return js.get_static(state, "active");
        }
        let join = Join {
            js,
            host: self.host.clone(),
            state: state.clone(),
            engine: js.get_static(state, "engine")?,
            lead: js.get_static(state, "lead")?,
            sinks: js.get_static(state, "sinks")?,
        };
        let first = arg.first().cloned().unwrap_or_else(|| js.undefined());
        let open = || self.h("open", &[join.engine.clone(), join.lead.clone(), kind.clone()]);
        if js.equal(kind, &js.string("observe")) {
            if self.flag(&open()?, "retain")? {
                js.set_static(state, "interim", &first)?;
            }
            return Ok(js.undefined());
        }
        let start = || {
            let quiet = js.equal(kind, &js.string("quiet"));
            if quiet {
                join.check(&first)?;
            }
            let ticket = open()?;
            if self.is(&ticket, "kind", "busy")? {
                return Err(js.throw(js.new_instance("Error", &[js.get_static(&ticket, "message")?])?));
            }
            if self.is(&ticket, "kind", "join")? {
                return js.call_static(&join.sinks, "join", &[js.get_static(state, "active")?, first]);
            }
            let input = if quiet {
                Input::Quiet(first)
            } else {
                Input::Run(first, arg.get(1).cloned().unwrap_or_else(|| js.undefined()))
            };
            let driver = join.clone();
            let pending = promise(js, move |job| driver.run(job, ticket, input))?;
            js.set_static(state, "active", &pending)?;
            let pair = js.record_static(&[("state", state.clone()), ("pending", pending.clone())])?;
            let release = self.bind(&pair, Self::release_join)?;
            js.call_static(&pending, "then", &[release.clone(), release])?;
            Ok(pending)
        };
        start().or_else(|e| js.adopt_result(|| Err(e)))
    }
    fn release_join(&self, pair: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let state = js.get_static(pair, "state")?;
        if js.equal(&js.get_static(&state, "active")?, &js.get_static(pair, "pending")?) {
            js.set_static(&state, "active", &js.undefined())?;
            js.set_static(&state, "interim", &js.undefined())?;
        }
        Ok(js.undefined())
    }
}
enum Input<V> {
    Run(V, V),
    Quiet(V),
}
impl<J: Js> Join<J> {
    fn check(&self, signal: &J::Value) -> JsResult<J, ()> {
        if !self.js.nullish(signal) {
            // int32y run-lead-synthesis.ts:55,67,138
            self.js
                .call_labeled(signal, ("throwIfAborted", "signal?.throwIfAborted"), &[])?;
        }
        Ok(())
    }
    fn host(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js
            .invoke(&self.js.get(&self.host, key)?, &self.js.undefined(), args)
    }
    fn quiet_options(&self, signal: J::Value) -> JsResult<J> {
        if self.js.is_undefined(&signal) {
            Ok(signal)
        } else {
            self.js.record_static(&[("signal", signal)])
        }
    }
    fn cancel_reason(&self, cancel: &J::Value, error: J::Value, failure: Option<J::Value>) -> J::Value {
        if self.js.equal(cancel, &self.js.string("wrapped")) {
            error
        } else {
            failure.unwrap_or_else(|| self.js.undefined())
        }
    }
    async fn run(self, job: Scope<J>, ticket: J::Value, input: Input<J::Value>) -> JsResult<J> {
        let js = self.js;
        let quiet = matches!(input, Input::Quiet(_));
        let result = async {
            let (latest, options) = match input {
                Input::Run(first, options) => (
                    job.wait_result(Ok(js.invoke(&first, &js.undefined(), &[])?)).await?,
                    options,
                ),
                Input::Quiet(signal) => {
                    let opt = self.quiet_options(signal)?;
                    (js.undefined(), js.call_static(&self.sinks, "leadInvocation", &[opt])?)
                }
            };
            let driver = self.clone();
            let task = ticket.clone();
            let value = job
                .wait_result(Ok(promise(js, move |scope| {
                    driver.drive(scope, task, (latest, options))
                })?))
                .await?;
            Ok(if quiet { js.undefined() } else { value })
        }
        .await;
        let result = match result {
            Ok(v) => Ok(v),
            Err(e) => Err(js.caught(e)?),
        };
        let reason = if quiet { None } else { result.as_ref().err().cloned() };
        job.wait_result(Ok(self.finish(ticket, reason, false)?)).await?;
        result.map_err(|v| js.throw(v))
    }
    fn finish(&self, ticket: J::Value, failure: Option<J::Value>, timeout: bool) -> JsResult<J> {
        let js = self.js;
        let join = self.clone();
        promise(js, move |job| async move {
            let id = js.get_static(&ticket, "invocation")?;
            let closing = join.host(
                "endJoin",
                &[
                    join.engine.clone(),
                    join.sinks.clone(),
                    id.clone(),
                    js.boolean(timeout),
                    js.boolean(failure.is_some()),
                    js.get_static(&ticket, "synthesis")?,
                ],
            )?;
            let message = js.get_static(&closing, "error")?;
            let error = if js.is_undefined(&message) {
                js.undefined()
            } else {
                js.new_instance(
                    "Error",
                    &[
                        message,
                        js.record_static(&[("cause", js.get_static(&ticket, "cause")?)])?,
                    ],
                )?
            };
            let cancel = js.get_static(&closing, "cancel")?;
            if js.truthy(&cancel) {
                let reason = join.cancel_reason(&cancel, error.clone(), failure);
                let pending = js.call_static(&join.sinks, "cancel", &[js.get_static(&closing, "members")?, reason])?;
                job.wait_result(Ok(pending)).await?;
                join.host("confirmJoin", &[join.engine.clone(), join.sinks.clone(), id])?;
            }
            if js.truthy(&error) {
                return Err(js.throw(error));
            }
            Ok(js.undefined())
        })
    }
}
impl<J: Js> Join<J> {
    async fn drive(self, job: Scope<J>, ticket: J::Value, (mut latest, options): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let signal = js.opt_get_static(&options, "signal")?;
        let mut deadline = js.undefined();
        let mut wake = js.undefined();
        loop {
            self.check(&signal)?;
            let update = self.host(
                "advanceJoin",
                &[
                    self.engine.clone(),
                    self.sinks.clone(),
                    js.get_static(&ticket, "invocation")?,
                    wake,
                    js.get_static(&self.lead, "isRunning")?,
                ],
            )?;
            let step = js.get_static(&update, "step")?;
            let action = js.get_static(&step, "action")?;
            match js.text(&js.opt_get_static(&action, "op")?).as_deref() {
                Some("finish") => return Ok(latest),
                Some("throw") => {
                    return Err(js.throw(js.new_instance("Error", &[js.get_static(&step, "message")?])?));
                }
                Some("callUser") => (),
                _ => {
                    return Err(js.throw(js.new_instance("TypeError", &[js.get_static(&ticket, "invalid")?])?));
                }
            }
            let timeout = js.get_static(&step, "timeoutMs")?;
            let timer = self.timer(&mut deadline, timeout)?;
            if js.truthy(&js.get_static(&step, "signal")?) {
                self.append_signal(&action, &signal, &timer)?;
            }
            let value = async {
                let pending = self.issue(&action, &options, &signal)?;
                job.wait_result(Ok(pending)).await
            }
            .await;
            match value {
                Ok(v) if js.truthy(&js.get_static(&step, "save")?) => latest = v,
                Ok(_) => (),
                Err(e) => {
                    let reason = js.caught(e)?;
                    let expiry = self.rejected((&step, &ticket), (&signal, &timer), reason)?;
                    job.wait_result(Ok(expiry)).await?;
                }
            }
            wake = js.get_static(&step, "ticket")?;
        }
    }
    fn timer(&self, deadline: &mut J::Value, timeout: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&timeout) {
            return Ok(js.undefined());
        }
        if js.nullish(deadline) {
            *deadline = js.call_static(&js.global_value("AbortSignal")?, "timeout", &[timeout])?;
        }
        Ok(deadline.clone())
    }
    fn issue(&self, action: &J::Value, options: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        match js.text(&js.get_static(action, "key")?).as_deref() {
            Some("take") => {
                let value = js.get_static(&self.state, "interim")?;
                js.set_static(&self.state, "interim", &js.undefined())?;
                Ok(value)
            }
            Some("idle") => js.call_static(&self.lead, "whenIdle", from_ref(signal)),
            Some("wake") => js.call_static(&self.lead, "runPending", from_ref(options)),
            Some("wait") => {
                let args = js.get_static(action, "args")?;
                let members = js.get_static(&args, "0")?;
                let active = js.get_static(&args, "1")?;
                js.call_static(&self.sinks, "wait", &[members, active])
            }
            _ => Err(js.error("TypeError", "Invalid join capability")),
        }
    }
    fn append_signal(&self, action: &J::Value, signal: &J::Value, timer: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let active = if js.truthy(signal) && js.truthy(timer) {
            js.call_static(
                &js.global_value("AbortSignal")?,
                "any",
                &[js.array(&[signal.clone(), timer.clone()])?],
            )?
        } else if js.nullish(timer) {
            signal.clone()
        } else {
            timer.clone()
        };
        js.call_static(&js.get_static(action, "args")?, "push", &[active])?;
        Ok(())
    }
    fn rejected(
        &self,
        (step, ticket): (&J::Value, &J::Value),
        (signal, timer): (&J::Value, &J::Value),
        reason: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&js.get_static(step, "caller")?) {
            self.check(signal)?;
        }
        let expired =
            js.truthy(&js.opt_get_static(timer, "aborted")?) && js.equal(&reason, &js.get_static(timer, "reason")?);
        let reply = js.get(step, if expired { "deadline" } else { "rejected" })?;
        let key = js.get_static(&reply, "key")?;
        if js.equal(&key, &js.string("expire")) {
            return self.finish(ticket.clone(), Some(reason), true);
        }
        if js.equal(&key, &js.string("synthesis")) {
            let message = if js.is_instance(&reason, &js.global_value("Error")?)? {
                self.host("message", from_ref(&reason))?
            } else {
                js.invoke(&js.global_value("String")?, &js.undefined(), from_ref(&reason))?
            };
            js.set_static(ticket, "synthesis", &message)?;
            js.set_static(ticket, "cause", &reason)?;
        }
        Err(js.throw(reason))
    }
}
