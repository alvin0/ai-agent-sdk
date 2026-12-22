mod acks;
mod batches;
mod drain;
mod report;

use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    session::{freeze, property},
};

pub(in crate::js_glue) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let owner = js.get(args, "0")?;
    let queue = Scheduler {
        js,
        state: js.record(&[
            ("store", js.get(args, "1")?),
            ("resource", js.get(args, "2")?),
            ("registrations", js.get(args, "3")?),
            ("hooks", js.get(args, "5")?),
        ])?,
    };
    queue.initialize(js.get(args, "4")?)?;
    for name in [
        "requestDrain",
        "flush",
        "checkpointRun",
        "stopAdmission",
        "seal",
        "health",
    ] {
        let method = queue.callback(move |queue, args| queue.dispatch(name, args))?;
        property(js, &owner, name, ("value", method))?;
    }
    Ok(js.undefined())
}

struct Scheduler<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Scheduler<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, &value)
    }

    fn field(&self, key: &str, field: &str) -> JsResult<J> {
        self.js.get(&self.get(key)?, field)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&self.field("hooks", name)?, &js.undefined(), args)
    }

    fn construct(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.construct(&self.field("hooks", name)?, args)
    }

    fn callback(&self, function: impl Fn(Self, &[J::Value]) -> JsResult<J> + 'static) -> JsResult<J> {
        callback_with(self.js, &self.state, move |js, state, args| {
            function(Self { js, state }, args)
        })
    }

    fn arg(&self, args: &[J::Value], index: usize) -> J::Value {
        args.get(index).cloned().unwrap_or_else(|| self.js.undefined())
    }

    fn flag(&self, key: &str) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.get(key)?))
    }

    fn js_number(&self, value: &J::Value) -> f64 {
        self.js.numeric(value).unwrap_or(f64::NAN)
    }

    fn size(&self, key: &str) -> JsResult<J, f64> {
        Ok(self.js_number(&self.field(key, "size")?))
    }

    fn contains(&self, key: &str, value: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.call(key, "has", std::slice::from_ref(value))?))
    }

    fn registrations(&self) -> JsResult<J, Vec<J::Value>> {
        self.js.elements(&self.get("registrations")?)
    }

    fn index(&self, index: usize) -> J::Value {
        self.js.number(f64::from(u32::try_from(index).unwrap_or(u32::MAX)))
    }

    fn counter(&self, key: &str, increment: J::Value) -> JsResult<J, ()> {
        self.set(key, self.hook("saturatingCounterAdd", &[self.get(key)?, increment])?)
    }

    fn platform(&self, method: &str) -> JsResult<J> {
        self.js.call(&self.field("resources", "platform")?, method, &[])
    }

    fn iterable(&self, iterator: J::Value) -> JsResult<J, Vec<J::Value>> {
        self.js
            .elements(&self.js.call(&self.js.global_value("Array")?, "from", &[iterator])?)
    }

    fn dispatch(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        match name {
            "flush" => self.schedule(
                self.call("store", "activeEntries", &[])?,
                self.arg(args, 0),
                self.arg(args, 1),
            ),
            "checkpointRun" => self.schedule(
                self.call("store", "runEntries", &[self.arg(args, 0), self.arg(args, 1)])?,
                self.arg(args, 2),
                self.arg(args, 3),
            ),
            "seal" => {
                self.seal()?;
                Ok(js.undefined())
            }
            "stopAdmission" => self.call("store", "seal", &[]),
            "health" => self.health(),
            _ => {
                let request = self.arg(args, 0);
                let request = if js.is_undefined(&request) {
                    js.object()?
                } else {
                    request
                };
                self.call("drain", "request", &[request])
            }
        }
    }

    fn initialize(&self, runtime: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let default = self.field("hooks", "timeoutMs")?;
        let (resources, timeout) = if js.is_instance(&runtime, &self.field("hooks", "RuntimeResources")?)? {
            (runtime, default)
        } else {
            let timeout = js.get(&runtime, "drainTimeoutMs")?;
            let timeout = if js.nullish(&timeout) { default } else { timeout };
            (js.get(&runtime, "resources")?, timeout)
        };
        self.set("resources", resources)?;
        self.set("timeout", timeout)?;
        for (key, class) in [
            ("tasks", "Set"),
            ("assigned", "WeakSet"),
            ("pending", "WeakMap"),
            ("delivered", "WeakSet"),
            ("finished", "WeakSet"),
            ("failed", "WeakSet"),
        ] {
            self.set(key, js.new_instance(class, &[])?)?;
        }
        self.set("tail", js.call(&js.global_value("Promise")?, "resolve", &[])?)?;
        for key in ["exported", "exporterFailures", "flushTimeouts", "foregroundWaiting"] {
            self.set(key, js.number(0.0))?;
        }
        self.set("requiredFailure", js.boolean(false))?;
        self.initialize_drain()
    }

    fn seal(&self) -> JsResult<J, ()> {
        if self.flag("sealed")? {
            return Ok(());
        }
        self.set("sealed", self.js.boolean(true))?;
        self.call("drain", "stop", &[])?;
        self.call("store", "seal", &[])?;
        for task in self.iterable(self.call("tasks", "values", &[])?)? {
            self.js.call(&self.js.get(&task, "checkpoint")?, "seal", &[])?;
        }
        Ok(())
    }

    fn health(&self) -> JsResult<J> {
        let js = self.js;
        let health = js.record(&[
            ("exported", self.get("exported")?),
            ("exporterFailures", self.get("exporterFailures")?),
            ("flushTimeouts", self.get("flushTimeouts")?),
            ("requiredFailure", self.get("requiredFailure")?),
        ])?;
        let last = self.get("lastExportAt")?;
        if !js.is_undefined(&last) {
            js.define(&health, "lastExportAt", &last)?;
        }
        freeze(js, health)
    }
}
