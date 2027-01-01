//! Lead join. Each of run, drive and finish is a separate promise because
//! consumers observe the corresponding await boundaries.
use super::{Flow, Js, JsResult};
use crate::js_glue::promise::{Scope, promise};
use crate::team::coordination::join::{Answer, Cause};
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
        let [engine, lead, sinks] = js.read_slots(state, ["engine", "lead", "sinks"])?;
        let join = Join {
            js,
            host: self.host.clone(),
            state: state.clone(),
            engine,
            lead,
            sinks,
        };
        let first = arg.first().cloned().unwrap_or_else(|| js.undefined());
        let open = || self.h("open", &[state.clone(), kind.clone(), join.sinks.clone()]);
        if js.equal(kind, &js.string("observe")) {
            if self.flag(&open()?, "retain")? {
                js.set_static(state, "interim", &first)?;
            }
            return Ok(js.undefined());
        }
        if js.equal(kind, &js.string("failed")) {
            return join.record_failure(first);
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
                let active = js.get_static(state, "active")?;
                let joined = js.call_static(&join.sinks, "join", &[active, first.clone()])?;
                // The next look at the team also tells this caller about a failure of the lead.
                let caller = js.record_static(&[("state", state.clone()), ("signal", first)])?;
                return js.call_static(&joined, "then", &[self.bind(&caller, Self::look_again)?]);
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
    fn look_again(&self, caller: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let quiet = [js.string("quiet"), js.get_static(caller, "signal")?];
        let state = js.get_static(caller, "state")?;
        // Disposal can finish the joined run before this caller checks again.
        let closed = js.get_static(&js.get_static(&state, "sinks")?, "closed")?;
        if js.truthy(&js.opt_get_static(&closed, "aborted")?) {
            return Ok(js.undefined());
        }
        self.join_action(&state, &quiet)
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
    fn record_failure(&self, message: J::Value) -> JsResult<J> {
        let kind = self.js.string("failed");
        self.host("open", &[self.state.clone(), kind, self.js.undefined(), message])
    }
    async fn run(self, job: Scope<J>, ticket: J::Value, input: Input<J::Value>) -> JsResult<J> {
        let js = self.js;
        let quiet = matches!(input, Input::Quiet(_));
        let (Input::Run(_, caller) | Input::Quiet(caller)) = &input;
        let caller = caller.clone();
        let result = async {
            let (latest, signal) = match input {
                Input::Run(first, signal) => (
                    job.wait_result(Ok(js.invoke(&first, &js.undefined(), &[])?)).await?,
                    signal,
                ),
                Input::Quiet(signal) => (js.undefined(), signal),
            };
            let driver = self.clone();
            let task = ticket.clone();
            let value = job
                .wait_result(Ok(promise(js, move |scope| {
                    driver.drive(scope, task, (latest, signal))
                })?))
                .await?;
            Ok(if quiet { js.undefined() } else { value })
        }
        .await;
        let result = match result {
            Ok(v) => Ok(v),
            Err(e) => Err(js.caught(e)?),
        };
        let reason = result.as_ref().err().cloned();
        let aborted = !quiet && reason.is_some() && js.truthy(&js.opt_get_static(&caller, "aborted")?);
        let cause = Cause::conclude(!quiet, reason.is_some(), aborted);
        job.wait_result(Ok(self.finish(ticket, cause.zip(reason))?)).await?;
        result.map_err(|v| js.throw(v))
    }
    fn finish(&self, ticket: J::Value, end: Option<(Cause, J::Value)>) -> JsResult<J> {
        let js = self.js;
        let join = self.clone();
        promise(js, move |job| async move {
            let id = js.get_static(&ticket, "invocation")?;
            let (cause, failure) = end.unzip();
            let aborted = cause == Some(Cause::Abort);
            let stopped = if aborted {
                let reason = failure.clone().unwrap_or_else(|| js.undefined());
                js.call_static(&join.sinks, "cancelLead", &[reason])?
            } else {
                js.undefined()
            };
            let closing = join.host(
                "endJoin",
                &[
                    join.engine.clone(),
                    join.sinks.clone(),
                    id.clone(),
                    js.boolean(cause == Some(Cause::Timeout)),
                    js.boolean(failure.is_some()),
                    js.boolean(aborted),
                ],
            )?;
            if js.truthy(&js.get_static(&closing, "cancel")?) {
                let reason = failure.unwrap_or_else(|| js.undefined());
                let pending = js.call_static(&join.sinks, "cancel", &[js.get_static(&closing, "members")?, reason])?;
                job.wait_result(Ok(pending)).await?;
                join.host("confirmJoin", &[join.engine.clone(), join.sinks.clone(), id])?;
            }
            if !js.is_undefined(&stopped) {
                job.wait_result(Ok(stopped)).await?;
            }
            Ok(js.undefined())
        })
    }
}
impl<J: Js> Join<J> {
    async fn drive(self, job: Scope<J>, ticket: J::Value, (latest, signal): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let mut deadline = js.undefined();
        let mut wake = js.undefined();
        let mut answers = Answer::default();
        answers.record(false, Some(latest));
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
                    js.boolean(answers.stopped()),
                ],
            )?;
            let step = js.get_static(&update, "step")?;
            let action = js.get_static(&step, "action")?;
            match js.text(&js.opt_get_static(&action, "op")?).as_deref() {
                Some("finish") if js.truthy(&js.get_static(&step, "follow")?) => {
                    return job.wait_result(Ok(self.follow(signal)?)).await;
                }
                Some("finish") => return Ok(answers.take().unwrap_or_else(|| js.undefined())),
                Some("throw") => return Err(self.failed(&step)?),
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
                let pending = self.issue(&action, &signal)?;
                job.wait_result(Ok(pending)).await
            }
            .await;
            match value {
                Ok(v) if js.truthy(&js.get_static(&step, "save")?) => {
                    answers.record(self.wakes(&action)?, (!js.is_undefined(&v)).then_some(v));
                }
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
    /// A run has taken over the join of this host, which now waits for that run.
    fn follow(&self, signal: J::Value) -> JsResult<J> {
        let js = self.js;
        let caller = js.record_static(&[("state", self.state.clone()), ("signal", signal)])?;
        let flow = Flow {
            js,
            host: self.host.clone(),
            runtime: js.undefined(),
        };
        flow.look_again(&caller, &[])
    }
    /// Without a message the team is closed, and its signal has the reason.
    fn failed(&self, step: &J::Value) -> JsResult<J, J::Error> {
        let js = self.js;
        let message = js.get_static(step, "message")?;
        Ok(js.throw(if js.is_undefined(&message) {
            js.get_static(&js.get_static(&self.sinks, "closed")?, "reason")?
        } else {
            js.new_instance("Error", &[message])?
        }))
    }
    fn wakes(&self, action: &J::Value) -> JsResult<J, bool> {
        Ok(self
            .js
            .equal(&self.js.get_static(action, "key")?, &self.js.string("wake")))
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
    fn issue(&self, action: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        match js.text(&js.get_static(action, "key")?).as_deref() {
            Some("take") => {
                let value = js.get_static(&self.state, "interim")?;
                js.set_static(&self.state, "interim", &js.undefined())?;
                Ok(value)
            }
            Some("idle") => js.call_static(&self.lead, "whenIdle", from_ref(signal)),
            Some("wake") => js.call_static(&self.sinks, "wakeRun", from_ref(signal)),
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
            return self.finish(ticket.clone(), Some((Cause::Timeout, reason)));
        }
        if js.equal(&key, &js.string("advance")) {
            if self.wakes(&js.get_static(step, "action")?)? {
                self.record_failure(self.host("message", from_ref(&reason))?)?;
            }
            return Ok(js.undefined());
        }
        Err(js.throw(reason))
    }
}
