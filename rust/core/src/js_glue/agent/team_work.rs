mod lifecycle;

use super::{Js, JsResult, team_support, team_wake_state::Wake};
use crate::js_glue::{
    promise::{Deferred, Scope, promise},
    team_signals::{combine, optional_deadline},
};
use crate::team::teardown;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let work = Work {
        js,
        instance: js.get(&args, "1")?,
        hooks,
    };
    let input = js.get(&args, "2")?;
    match operation.as_str() {
        "init" => work.init(input),
        "signal" => work.signal(),
        "trackSettlement" => work.track(input, js.get(&args, "3")?),
        "whenIdle" => promise(js, |scope| async move {
            work.when_idle(scope, input, js.get(&args, "3")?).await
        }),
        "cancel" => promise(js, |scope| async move {
            work.cancel(scope, input, js.get(&args, "3")?).await
        }),
        "scheduleWake" => work.schedule(input, js.get(&args, "3")?),
        "dispose" => work.dispose(input),
        "assertActive" => work.active(),
        _ => Err(js.error("TypeError", "Unknown team work command")),
    }
}

#[derive(Clone)]
struct Work<J: Js> {
    js: J,
    instance: J::Value,
    hooks: J::Value,
}

impl<J: Js> Work<J> {
    fn init(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        self.set("options", &options)?;
        self.set("lifecycle", &js.new_instance("AbortController", &[])?)?;
        self.set("settlements", &js.new_instance("WeakMap", &[])?)?;
        self.set("disposed", &js.boolean(false))?;
        Ok(js.undefined())
    }

    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.instance, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.instance, key, value)
    }

    fn option(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.get("options")?, key)
    }

    fn host(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("options")?, key, args)
    }

    fn helper(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn signal(&self) -> JsResult<J> {
        self.js.get(&self.get("lifecycle")?, "signal")
    }

    fn iterable(&self, values: J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        js.elements(&js.call(&js.global_value("Array")?, "from", &[values])?)
    }

    fn remote(&self, member: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.equal(&js.get(member, "kind")?, &js.string("remote")))
    }

    fn track(&self, member: J::Value, completion: J::Value) -> JsResult<J> {
        let js = self.js;
        let settlements = self.get("settlements")?;
        js.call(&settlements, "set", &[member.clone(), completion.clone()])?;
        let clear = js.function5(move |[settlements, member, completion, _, _]| {
            let key = std::slice::from_ref(&member);
            if js.equal(&js.call(&settlements, "get", key)?, &completion) {
                js.call(&settlements, "delete", key)?;
            }
            Ok(js.undefined())
        })?;
        let clear = js.bind_private(&clear, &[js.undefined(), settlements, member, completion.clone()])?;
        js.call(&completion, "then", &[clear.clone(), clear])?;
        Ok(js.undefined())
    }

    async fn when_idle(self, scope: Scope<J>, member: J::Value, signal: J::Value) -> JsResult<J> {
        if self.remote(&member)? {
            return self.remote_idle(&scope, &member, &signal).await;
        }
        let js = self.js;
        let key = std::slice::from_ref(&member);
        let settlements = self.get("settlements")?;
        let wake = Wake::get(js, &member)?;
        loop {
            let requested = wake.requested()?;
            let task = js.get(&member, "wakeTask")?;
            let settlement = js.call(&settlements, "get", key)?;
            let held = js.get(&member, "pendingStart")?;
            self.wait_optional(&scope, held, &signal).await?;
            self.wait_optional(&scope, task, &signal).await?;
            scope
                .wait_result(js.call(&js.get(&member, "session")?, "whenIdle", std::slice::from_ref(&signal)))
                .await?;
            self.wait_optional(&scope, settlement.clone(), &signal).await?;
            if js.equal(&js.call(&settlements, "get", key)?, &settlement)
                && js.truthy(&team_support::idle(js, &member, requested)?)
            {
                return Ok(js.undefined());
            }
        }
    }

    async fn wait_optional(&self, scope: &Scope<J>, task: J::Value, signal: &J::Value) -> JsResult<J, ()> {
        if !self.js.is_undefined(&task) {
            scope.wait_result(abortable(self.js, task, signal)).await?;
        }
        Ok(())
    }

    async fn remote_idle(&self, scope: &Scope<J>, member: &J::Value, signal: &J::Value) -> JsResult<J> {
        let js = self.js;
        loop {
            let tail = js.get(member, "tail")?;
            scope.wait_result(abortable(js, tail.clone(), signal)).await?;
            if teardown::remote_idle(js.equal(&tail, &js.get(member, "tail")?), || {
                js.get(member, "pending").map(|value| js.equal(&value, &js.number(0.0)))
            })? {
                return Ok(js.undefined());
            }
        }
    }

    fn schedule(&self, member: J::Value, seq: J::Value) -> JsResult<J> {
        let js = self.js;
        self.active()?;
        let wake = Wake::get(js, &member)?;
        let existing = !js.is_undefined(&js.get(&member, "wakeTask")?);
        if !wake.request(seq, existing)? {
            return Ok(js.undefined());
        }
        let controller = js.new_instance("AbortController", &[])?;
        js.set(&member, "wakeController", &controller)?;
        let signal = combine(
            js,
            &[
                self.signal()?,
                js.get(&controller, "signal")?,
                optional_deadline(js, self.option("operationTimeoutMs")?)?,
            ],
        )?;
        let pending = self.helper("runWakeLoop", &[member.clone(), signal, self.get("options")?])?;
        let ticket = js.record(&[("member", member.clone()), ("controller", controller)])?;
        let callback = js.function(move |[work, ticket, _]| Self::finish_wake(js, work, ticket))?;
        let callback = js.bind_private(&callback, &[js.undefined(), self.instance.clone(), ticket.clone()])?;
        let task = js.call(&pending, "finally", &[callback])?;
        js.set(&ticket, "task", &task)?;
        js.set(&member, "wakeTask", &task)?;
        Ok(js.undefined())
    }

    fn finish_wake(js: J, work: J::Value, ticket: J::Value) -> JsResult<J> {
        let member = js.get(&ticket, "member")?;
        for (field, entry) in [("wakeTask", "task"), ("wakeController", "controller")] {
            if js.equal(&js.get(&member, field)?, &js.get(&ticket, entry)?) {
                js.set(&member, field, &js.undefined())?;
            }
        }
        let wake = Wake::get(js, &member)?;
        if wake.pending()? {
            let seq = wake.requested()?;
            js.call(&work, "scheduleWake", &[member, seq])?;
        }
        Ok(js.undefined())
    }

    fn active(&self) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&self.get("disposed")?) {
            let (prefix, suffix) = teardown::DISPOSED;
            let message = concat(js, prefix, &[self.option("id")?, js.string(suffix)])?;
            return Err(js.throw(js.new_instance("Error", &[message])?));
        }
        Ok(js.undefined())
    }
}

fn concat<J: Js>(js: J, head: &str, values: &[J::Value]) -> JsResult<J> {
    let prototype = js.get(&js.global_value("String")?, "prototype")?;
    js.invoke(&js.get(&prototype, "concat")?, &js.string(head), values)
}

fn abortable<J: Js>(js: J, pending: J::Value, signal: &J::Value) -> JsResult<J> {
    let maybe_race = || {
        if js.is_undefined(signal) {
            return Ok(pending);
        }
        js.call(signal, "throwIfAborted", &[])?;
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::new(js)?;
        let abort =
            js.function(move |[signal, reject, _]| js.invoke(&reject, &js.undefined(), &[js.get(&signal, "reason")?]))?;
        let abort = js.bind_private(&abort, &[js.undefined(), signal.clone(), reject.clone()])?;
        js.listen(signal, &abort)?;
        let cleanup = js.function(move |[signal, abort, _]| {
            js.unlisten(&signal, &abort)?;
            Ok(js.undefined())
        })?;
        let cleanup = js.bind_private(&cleanup, &[js.undefined(), signal.clone(), abort])?;
        let settled = js.call(&pending, "then", &[resolve, reject])?;
        js.call(&settled, "finally", &[cleanup])?;
        Ok(promise)
    };
    let race = maybe_race()?;
    let deferred = Deferred::new(js)?;
    js.invoke(&deferred.resolve, &js.undefined(), &[race])?;
    Ok(deferred.promise)
}
