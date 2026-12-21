use super::{Operations, lease_step};
use crate::js_glue::composition::{policy, to_host};
use crate::js_glue::{Js, JsResult, callback::bind_callback, promise::Deferred, session::freeze};
use serde_json::{Value, json};

impl<J: Js> Operations<J> {
    pub(super) fn begin_close(&self, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let existing = self.get("quiescence")?;
        if !js.is_undefined(&existing) {
            return Ok(existing);
        }
        let timeout = self.timeout(js.get(&options, "timeoutMs")?)?;
        let caller = js.get(&options, "signal")?;
        let deadline = self.now()? + js.numeric(&timeout).unwrap_or(f64::NAN);
        let deferred = Deferred::new(js)?;
        self.set("quiescence", &deferred.promise)?;
        self.set("deadline", &js.number(deadline))?;
        self.lifecycle("startClose", [false; 2])?;
        let close = Closing {
            js,
            context: js.record_static(&[
                ("operations", self.state.clone()),
                ("caller", caller.clone()),
                ("resolve", deferred.resolve),
                ("entries", self.members("active")?),
                ("releases", js.array(&[])?),
            ])?,
        };
        let check = close.callback(|closing| closing.check())?;
        close.set("check", &check)?;
        self.call("listeners", "add", &[check])?;
        self.call(
            "root",
            "abort",
            &[js.new_instance("Error", &[js.string("Runtime is closing")])?],
        )?;
        close.set("abortComplete", &js.boolean(true))?;
        close.check()?;
        close.subscribe(self, caller, deadline)?;
        self.get("quiescence")
    }

    pub(super) fn finish_close(&self) -> JsResult<J> {
        let js = self.js;
        match self.lifecycle("finishClose", [false; 2])? {
            2 => {}
            1 => {
                self.call("resources", "close", &[])?;
            }
            _ => return Err(js.error("Error", "Runtime operations have not quiesced")),
        }
        Ok(js.undefined())
    }
}

struct Closing<J: Js> {
    js: J,
    context: J::Value,
}

impl<J: Js> Closing<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.context, key)
    }
    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.context, key, value)
    }
    fn owner(&self) -> JsResult<J, Operations<J>> {
        Ok(Operations {
            js: self.js,
            state: self.get("operations")?,
        })
    }
    fn flag(&self, key: &str) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.get(key)?))
    }

    fn callback(&self, action: impl Fn(Self) -> JsResult<J> + 'static) -> JsResult<J> {
        let js = self.js;
        bind_callback(js, &self.context, move |[context, _, _]| action(Self { js, context }))
    }

    fn check(&self) -> JsResult<J> {
        if !self.flag("abortComplete")? {
            return Ok(self.js.undefined());
        }
        let owner = self.owner()?;
        let aborted = owner.aborted(&self.get("caller")?)?;
        let settled = !aborted && self.js.numeric(&self.js.get_static(&owner.get("active")?, "size")?) == Some(0.0);
        match owner.lifecycle("quiescenceDecision", [aborted, settled])? {
            1 => self.finish("settled"),
            2 => self.finish("caller-abort"),
            _ => Ok(self.js.undefined()),
        }
    }

    fn retain_release(&self, release: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if self.flag("ended")? {
            js.invoke(&release, &js.undefined(), &[])?;
        } else {
            js.call(&self.get("releases")?, "push", &[release])?;
        }
        Ok(())
    }

    fn subscribe(&self, owner: &Operations<J>, caller: J::Value, deadline: f64) -> JsResult<J, ()> {
        let js = self.js;
        if !self.flag("ended")? && !js.is_undefined(&caller) {
            let abort = self.callback(|closing| closing.finish("caller-abort"))?;
            let release = owner.call("resources", "onAbort", &[caller, abort])?;
            self.retain_release(release)?;
        }
        if !self.flag("ended")? {
            let remaining = deadline - owner.now()?;
            if remaining <= 0.0 {
                self.finish("timeout")?;
            } else {
                let timeout = self.callback(|closing| closing.finish("timeout"))?;
                let release = owner.call("resources", "after", &[js.number(remaining.ceil()), timeout])?;
                self.retain_release(release)?;
            }
        }
        Ok(())
    }

    fn finish(&self, reason: &str) -> JsResult<J> {
        let js = self.js;
        if self.flag("ended")? {
            return Ok(js.undefined());
        }
        self.set("ended", &js.boolean(true))?;
        let owner = self.owner()?;
        owner.call("listeners", "delete", &[self.get("check")?])?;
        let releases = js.call(&self.get("releases")?, "splice", &[js.number(0.0)])?;
        for release in js.elements(&releases)?.into_iter().rev() {
            js.invoke(&release, &js.undefined(), &[])?;
        }
        let entries = js.elements(&self.get("entries")?)?;
        for entry in &entries {
            if lease_step(js, entry, "seal")? {
                js.call(&js.get(entry, "cancellation")?, "dispose", &[])?;
                owner.call("active", "delete", std::slice::from_ref(entry))?;
                js.invoke(&js.get(entry, "resolve")?, &js.undefined(), &[])?;
            }
        }
        let report = self.report(reason, &entries)?;
        owner.lifecycle("completeQuiescence", [false; 2])?;
        js.invoke(&self.get("resolve")?, &js.undefined(), &[report])
    }

    fn report(&self, reason: &str, entries: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let rows = entries
            .iter()
            .map(|entry| {
                let kind = js.text(&js.get_static(entry, "kind")?);
                let signal = js.get(&js.get(entry, "cancellation")?, "signal")?;
                let aborted = js.truthy(&js.get(&signal, "aborted")?);
                let settled = lease_step(js, entry, "isSettled")?;
                Ok(json!([kind, aborted, settled]))
            })
            .collect::<JsResult<J, Vec<_>>>()?;
        let portable = policy(
            js,
            "runtimeQuiescence",
            &json!({"reason": reason, "entries": rows}),
            |_, _| Ok(Value::Null),
        )?;
        let report = to_host(js, &portable)?;
        let operations = js.get(&report, "operations")?;
        for row in js.elements(&operations)? {
            freeze(js, row)?;
        }
        freeze(js, operations)?;
        freeze(js, report)
    }
}
