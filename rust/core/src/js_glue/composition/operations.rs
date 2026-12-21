mod close;

use crate::composition::{lease_transition, runtime_transition};
use crate::js_glue::{
    Js, JsResult,
    callback::bind_callback,
    promise::Deferred,
    session::{freeze, property},
};

pub(in crate::js_glue) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let owner = js.get_static(args, "0")?;
    let resources = js.get_static(args, "1")?;
    let platform = js.get_static(&resources, "platform")?;
    let operations = Operations {
        js,
        state: js.record_static(&[
            ("owner", owner.clone()),
            ("resources", resources),
            ("hooks", js.get_static(args, "2")?),
            ("active", js.new_instance("Set", &[])?),
            ("listeners", js.new_instance("Set", &[])?),
            ("root", js.call_static(&platform, "controller", &[])?),
            ("lifecycle", js.number(0.0)),
        ])?,
    };
    for name in [
        "status",
        "activeCount",
        "assertActive",
        "acquire",
        "execute",
        "beginClose",
        "remainingCloseMs",
        "closeDeadlineAt",
        "finishClose",
    ] {
        let dispatch = js.function5(move |[state, first, second, third, _]| {
            Operations { js, state }.method(name, [first, second, third])
        })?;
        let method = js.call_static(&dispatch, "bind", &[js.undefined(), operations.state.clone()])?;
        let kind = if matches!(name, "status" | "activeCount") {
            "get"
        } else {
            "value"
        };
        property(js, &owner, name, (kind, method))?;
    }
    Ok(js.undefined())
}

struct Operations<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Operations<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_object_static(&self.state, key)
    }
    fn set(&self, key: &'static str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set_static(&self.state, key, value)
    }

    fn call(&self, key: &'static str, method: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.get(key)?, method, args)
    }

    fn hook(&self, name: &'static str) -> JsResult<J> {
        self.js.get_object_static(&self.get("hooks")?, name)
    }

    fn now(&self) -> JsResult<J, f64> {
        let js = self.js;
        let platform = js.get_static(&self.get("resources")?, "platform")?;
        Ok(js
            .numeric(&js.call_static(&platform, "monotonicNow", &[])?)
            .unwrap_or(f64::NAN))
    }

    fn timeout(&self, value: J::Value) -> JsResult<J> {
        self.js
            .invoke(&self.hook("timeoutValue")?, &self.js.undefined(), &[value])
    }

    fn members(&self, key: &'static str) -> JsResult<J> {
        let js = self.js;
        js.call_static(&js.global_value("Array")?, "from", &[self.get(key)?])
    }

    fn agent_error(&self, message: &str, code: &str) -> JsResult<J, J::Error> {
        let js = self.js;
        Ok(js.throw(js.construct(&self.hook("AgentSdkError")?, &[js.string(message), js.string(code)])?))
    }

    fn cancelled(&self) -> JsResult<J, J::Error> {
        self.agent_error("Runtime operation was cancelled", "RUNTIME_OPERATION_ABORTED")
    }

    fn lifecycle(&self, method: &str, [caller_aborted, all_settled]: [bool; 2]) -> JsResult<J, u32> {
        let js = self.js;
        let state = snapshot(js, &self.get("lifecycle")?);
        let (next, result) = runtime_transition(method, state, caller_aborted, all_settled)
            .ok_or_else(|| js.error("Error", "Unknown runtime lifecycle transition"))?;
        if u64::from(next) != state {
            self.set("lifecycle", &js.number(f64::from(next)))?;
        }
        Ok(result)
    }

    fn status(&self) -> JsResult<J, &'static str> {
        Ok(match self.lifecycle("status", [false; 2])? {
            0 => "active",
            1 => "closing",
            _ => "closed",
        })
    }

    fn assert_active(&self) -> JsResult<J> {
        let status = self.status()?;
        if status == "active" {
            return Ok(self.js.undefined());
        }
        let code = if status == "closed" {
            "RUNTIME_CLOSED"
        } else {
            "RUNTIME_CLOSING"
        };
        Err(self.agent_error("Runtime is not accepting operations", code)?)
    }

    fn method(&self, name: &str, [first, second, third]: [J::Value; 3]) -> JsResult<J> {
        let js = self.js;
        match name {
            "status" => Ok(js.string(self.status()?)),
            "activeCount" => js.get_static(&self.get("active")?, "size"),
            "assertActive" => self.assert_active(),
            "acquire" => self.acquire(first, second),
            "execute" => self.execute(first, second, third),
            "beginClose" => self.begin_close(first),
            "closeDeadlineAt" => self.close_deadline(),
            "remainingCloseMs" => js.call(
                &js.global_value("Math")?,
                "max",
                &[
                    js.number(0.0),
                    js.number(js.numeric(&self.close_deadline()?).unwrap_or(f64::NAN) - self.now()?),
                ],
            ),
            _ => self.finish_close(),
        }
    }

    fn close_deadline(&self) -> JsResult<J> {
        let deadline = self.get("deadline")?;
        if self.js.is_undefined(&deadline) {
            return Err(self.js.error("Error", "Runtime close has not started"));
        }
        Ok(deadline)
    }

    fn acquire(&self, kind: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = self.get("owner")?;
        js.call_static(&owner, "assertActive", &[])?;
        if !js.truthy(&js.call(
            &self.hook("RUNTIME_OPERATION_KINDS")?,
            "includes",
            std::slice::from_ref(&kind),
        )?) {
            return Err(js.error("TypeError", "Unknown runtime operation kind"));
        }
        let options = if js.is_undefined(&options) {
            js.object()?
        } else {
            options
        };
        let caller = js.get_static(&options, "signal")?;
        let timeout = js.get_static(&options, "timeoutMs")?;
        if !js.is_undefined(&timeout) {
            self.timeout(timeout.clone())?;
        }
        if self.aborted(&caller)? {
            return Err(self.cancelled()?);
        }
        js.call_static(&owner, "assertActive", &[])?;
        let mut signals = vec![js.get_static(&self.get("root")?, "signal")?];
        if !js.is_undefined(&caller) {
            signals.push(caller);
        }
        let cancellation = self.call("resources", "cancellation", &[js.array(&signals)?, timeout])?;
        let deferred = Deferred::new(js)?;
        let entry = js.record_static(&[
            ("kind", kind),
            ("cancellation", cancellation.clone()),
            ("resolve", deferred.resolve),
            ("lease", js.number(0.0)),
            ("operations", self.state.clone()),
        ])?;
        if let Err(error) = js.call_static(&owner, "assertActive", &[]) {
            js.call_static(&cancellation, "dispose", &[])?;
            return Err(error);
        }
        self.call("active", "add", std::slice::from_ref(&entry))?;
        self.lease_view(&entry, &cancellation, deferred.promise)
    }

    fn lease_view(&self, entry: &J::Value, cancellation: &J::Value, when_sealed: J::Value) -> JsResult<J> {
        let js = self.js;
        let publish = bind_callback(js, entry, move |[entry, commit, _]| {
            let owner = Self {
                js,
                state: js.get_static(&entry, "operations")?,
            };
            if !lease_step(js, &entry, "isOpen")? || owner.status()? == "closed" {
                return Ok(js.boolean(false));
            }
            js.invoke(&commit, &js.undefined(), &[])?;
            Ok(js.boolean(true))
        })?;
        let settle = bind_callback(js, entry, move |[entry, _, _]| {
            let owner = Self {
                js,
                state: js.get_static(&entry, "operations")?,
            };
            owner.settle_entry(&entry)
        })?;
        freeze(
            js,
            js.record_static(&[
                ("signal", js.get_static(cancellation, "signal")?),
                ("whenSealed", when_sealed),
                ("publish", publish),
                ("settle", settle),
            ])?,
        )
    }

    fn settle_entry(&self, entry: &J::Value) -> JsResult<J> {
        let js = self.js;
        if lease_step(js, entry, "settle")? {
            self.call("active", "delete", std::slice::from_ref(entry))?;
            js.call_static(&js.get(entry, "cancellation")?, "dispose", &[])?;
            for listener in js.elements(&self.members("listeners")?)? {
                js.invoke(&listener, &js.undefined(), &[])?;
            }
        }
        Ok(js.undefined())
    }

    fn aborted(&self, signal: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.opt_get_static(signal, "aborted")?))
    }

    fn execute(&self, kind: J::Value, options: J::Value, work: J::Value) -> JsResult<J> {
        let js = self.js;
        let lease = self.call("owner", "acquire", &[kind, options])?;
        let context = js.record_static(&[("lease", lease.clone()), ("work", work), ("state", self.state.clone())])?;
        let check = |action| {
            bind_callback(js, &context, move |[context, result, _]| {
                Self::execute_step(js, &context, action, result)
            })
        };
        let promise = js.global_value("Promise")?;
        let start = js.call_static(&promise, "resolve", &[])?;
        let task = js.call_static(&start, "then", &[check("run")?])?;
        let task = js.call_static(&task, "then", &[check("return")?])?;
        let sealed = js.call_static(&js.get(&lease, "whenSealed")?, "then", &[check("sealed")?])?;
        let race = js.call_static(&promise, "race", &[js.array(&[task, sealed])?])?;
        let settle = bind_callback(js, &lease, move |[lease, _, _]| js.call_static(&lease, "settle", &[]))?;
        let result = js.call_static(&race, "finally", &[settle])?;
        js.call_static(&result, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        Ok(result)
    }
    fn execute_step(js: J, context: &J::Value, action: &str, result: J::Value) -> JsResult<J> {
        let owner = Self {
            js,
            state: js.get_static(context, "state")?,
        };
        let lease = js.get_static(context, "lease")?;
        if action == "sealed" || owner.aborted(&js.get_static(&lease, "signal")?)? {
            return Err(owner.cancelled()?);
        }
        if action == "run" {
            return js.invoke(&js.get_static(context, "work")?, &js.undefined(), &[lease]);
        }
        Ok(result)
    }
}

fn lease_step<J: Js>(js: J, entry: &J::Value, method: &str) -> JsResult<J, bool> {
    let previous = snapshot(js, &js.get_static(entry, "lease")?);
    let (next, result) =
        lease_transition(method, previous).ok_or_else(|| js.error("Error", "Unknown runtime lease transition"))?;
    if u64::from(next) != previous {
        js.set_static(entry, "lease", &js.number(f64::from(next)))?;
    }
    Ok(result)
}

fn snapshot<J: Js>(js: J, value: &J::Value) -> u64 {
    let value = js.numeric(value).unwrap_or_default();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "internal three-bit state"
    )]
    let value = value as u64;
    value
}
