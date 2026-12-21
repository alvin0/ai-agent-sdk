//! Host-identity registries the core runtime keeps beside live objects:
//! per-history session bindings, team observations and program child waits.
//! Each registry is a `WeakMap` stored on the caller's state object, so its
//! keys stay owned by the host and are released with it.

use super::{Js, JsResult};

struct Registry<J: Js> {
    js: J,
    state: J::Value,
}

struct Call<J: Js> {
    operation: String,
    first: J::Value,
    second: J::Value,
    third: J::Value,
}

fn open<J: Js>(js: J, args: &J::Value) -> JsResult<J, (Registry<J>, Call<J>)> {
    let registry = Registry {
        js,
        state: js.get_static(args, "1")?,
    };
    let call = Call {
        operation: js.text(&js.get_static(args, "0")?).unwrap_or_default(),
        first: js.get_static(args, "2")?,
        second: js.get_static(args, "3")?,
        third: js.get_static(args, "4")?,
    };
    Ok((registry, call))
}

/// Session bindings keyed by a history: request-boundary observers and queued input.
pub(super) fn session<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let (registry, call) = open(js, args)?;
    match call.operation.as_str() {
        "bindBoundary" => registry.bind("boundary", &call.first, &call.second),
        "observeBoundary" => registry.invoke("boundary", &call.first, &[call.second]),
        "bindQueued" => {
            registry.bind("queued", &call.first, &call.second)?;
            registry.bind("pending", &call.first, &call.third)
        }
        "hasQueued" => registry.ask("pending", &call.first),
        "deliverQueued" => registry.ask("queued", &call.first),
        _ => Err(js.error("TypeError", "Unknown session registry operation")),
    }
}

/// Team observations keyed by team, and the child context of each observed port.
pub(super) fn team<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let (registry, call) = open(js, args)?;
    match call.operation.as_str() {
        "register" => {
            registry.set("teams", &call.first, &call.second)?;
            js.call(&call.second, "bindProgress", &[call.first])?;
            Ok(js.undefined())
        }
        "record" => {
            js.opt_call(&registry.get("teams", &call.first)?, "record", &[call.second])?;
            Ok(js.undefined())
        }
        "observeSession" => registry.observe_session(call.first, call.second, call.third),
        "context" if js.is_undefined(&call.first) => Ok(js.undefined()),
        "context" => registry.get("contexts", &call.first),
        _ => Err(js.error("TypeError", "Unknown team registry operation")),
    }
}

/// Program waits handed from a tool call to the context its child runs in.
pub(super) fn waits<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let (registry, call) = open(js, args)?;
    match call.operation.as_str() {
        "attach" => registry.set("waits", &call.first, &call.second),
        "bind" => {
            let waits = registry.get("waits", &call.first)?;
            if js.truthy(&waits) {
                registry.set("waits", &call.second, &waits)?;
            }
            Ok(js.undefined())
        }
        "start" => js.opt_call(&registry.get("waits", &call.first)?, "start", &[]),
        _ => Err(js.error("TypeError", "Unknown program wait registry operation")),
    }
}

impl<J: Js> Registry<J> {
    fn map(&self, name: &str) -> JsResult<J> {
        let js = self.js;
        let existing = js.get(&self.state, name)?;
        if !js.is_undefined(&existing) {
            return Ok(existing);
        }
        let created = js.new_instance("WeakMap", &[])?;
        js.set(&self.state, name, &created)?;
        Ok(created)
    }

    fn get(&self, name: &str, key: &J::Value) -> JsResult<J> {
        self.js.call(&self.map(name)?, "get", std::slice::from_ref(key))
    }

    fn set(&self, name: &str, key: &J::Value, value: &J::Value) -> JsResult<J> {
        self.js.call(&self.map(name)?, "set", &[key.clone(), value.clone()])?;
        Ok(self.js.undefined())
    }

    /// An `undefined` value removes the binding.
    fn bind(&self, name: &str, key: &J::Value, value: &J::Value) -> JsResult<J> {
        if self.js.is_undefined(value) {
            self.js.call(&self.map(name)?, "delete", std::slice::from_ref(key))?;
            return Ok(self.js.undefined());
        }
        self.set(name, key, value)
    }

    /// Call the bound function, if any.
    fn invoke(&self, name: &str, key: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let bound = self.get(name, key)?;
        if js.nullish(&bound) {
            Ok(js.undefined())
        } else {
            js.invoke(&bound, &js.undefined(), args)
        }
    }

    /// Ask the bound predicate; a missing binding or a nullish reply reads as `false`.
    fn ask(&self, name: &str, key: &J::Value) -> JsResult<J> {
        let reply = self.invoke(name, key, &[])?;
        Ok(if self.js.nullish(&reply) {
            self.js.boolean(false)
        } else {
            reply
        })
    }

    fn observe_session(&self, team: J::Value, member: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let observation = self.get("teams", &team)?;
        if js.is_undefined(&observation) {
            return Ok(options);
        }
        let composed = js.call(&observation, "sessionOptions", &[member, options])?;
        let port = js.get(&composed, "observation")?;
        if !js.is_undefined(&port) {
            self.set("contexts", &port, &js.get(&observation, "childContext")?)?;
        }
        Ok(composed)
    }
}
