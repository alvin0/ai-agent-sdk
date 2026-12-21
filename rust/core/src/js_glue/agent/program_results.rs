use super::{Js, JsResult, overlay};
use crate::tool::program_results;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let instance = js.get(args, "1")?;
    let input = js.get(args, "2")?;
    let stores = stores(js, hooks)?;
    if operation == "create" {
        let defaults = crate::agent_loop::program_constants::DEFAULT_PROGRAM_RESULT_LIMITS;
        let defaults: Vec<_> = defaults
            .iter()
            .map(|(name, value)| (*name, js.number(f64::from(*value))))
            .collect();
        let limits = js.record(&defaults)?;
        js.spread(&limits, js.get(&input, "limits")?)?;
        let limits = freeze(js, limits)?;
        let state = js.record(&[
            ("limits", limits),
            ("now", js.get(&input, "now")?),
            ("newHandle", js.get(&input, "newHandle")?),
            ("entries", js.new_instance("Map", &[])?),
            ("totalBytes", js.number(0.0)),
            ("closed", js.boolean(false)),
        ])?;
        js.call(&stores, "set", &[instance, state])?;
        return Ok(js.undefined());
    }
    let state = js.call(&stores, "get", std::slice::from_ref(&instance))?;
    let entries = js.get(&state, "entries")?;
    let store = Store {
        js,
        hooks,
        state,
        instance,
        entries,
    };
    match operation.as_str() {
        "save" => store.save(&input),
        "load" => store.load(input, js.get(args, "3")?, &js.get(args, "4")?),
        "release" => store.release(input, js.get(args, "3")?),
        "close" => store.close(),
        "size" => js.get(&store.entries, "size"),
        "bytes" => store.get("totalBytes"),
        _ => Err(js.error("TypeError", "Unknown retained program result operation")),
    }
}

fn stores<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let stores = js.get(hooks, "stores")?;
    if !js.is_undefined(&stores) {
        return Ok(stores);
    }
    let stores = js.new_instance("WeakMap", &[])?;
    js.set(hooks, "stores", &stores)?;
    Ok(stores)
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

struct Store<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
    state: J::Value,
    instance: J::Value,
    entries: J::Value,
}

impl<J: Js> Store<'_, J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn set(&self, key: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, key, value)
    }

    fn number(&self, value: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        let value = js.global_call("Number", std::slice::from_ref(value))?;
        Ok(js.numeric(&value).unwrap_or(f64::NAN))
    }

    fn limit(&self, key: &str) -> JsResult<J, f64> {
        self.number(&self.js.get(&self.get("limits")?, key)?)
    }

    fn now(&self) -> JsResult<J> {
        let js = self.js;
        let callback = self.get("now")?;
        if js.nullish(&callback) {
            js.call(&js.global_value("Date")?, "now", &[])
        } else {
            js.invoke(&callback, &self.instance, &[])
        }
    }

    fn handle(&self) -> JsResult<J> {
        let js = self.js;
        let callback = self.get("newHandle")?;
        if js.nullish(&callback) {
            let suffix = js.call(self.hooks, "createOperationId", &[])?;
            js.call(&js.string("ph_"), "concat", &[suffix])
        } else {
            js.invoke(&callback, &self.instance, &[])
        }
    }

    fn refused(&self, reason: &str) -> JsResult<J> {
        self.js.record(&[("refused", self.js.string(reason))])
    }

    fn unavailable(&self, reason: &str) -> JsResult<J> {
        self.js.record(&[
            ("kind", self.js.string("unavailable")),
            ("reason", self.js.string(reason)),
        ])
    }

    fn save(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&self.get("closed")?) {
            return self.refused("closed");
        }
        self.evict_expired()?;
        let serialized = js.stringify(js.get(input, "value")?)?;
        let encoded = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[serialized])?;
        let bytes = self.number(&js.get(&encoded, "byteLength")?)?;
        if let Err(refusal) = program_results::admit(
            (bytes, self.limit("maxEntryBytes")?),
            (self.number(&js.get(&self.entries, "size")?)?, self.limit("maxEntries")?),
            (self.number(&self.get("totalBytes")?)?, self.limit("maxTotalBytes")?),
        ) {
            return self.refused(refusal.code());
        }
        let at = self.now()?;
        let handle = self.handle()?;
        if js.truthy(&js.call(&self.entries, "has", std::slice::from_ref(&handle))?) {
            return Err(js.error("Error", "retained result handle collided with a live entry"));
        }
        let entry = self.entry(input, at, bytes)?;
        js.call(&self.entries, "set", &[handle.clone(), entry])?;
        self.set("totalBytes", &js.number(self.number(&self.get("totalBytes")?)? + bytes))?;
        js.record(&[("handle", handle)])
    }

    fn entry(&self, input: &J::Value, stored_at: J::Value, bytes: f64) -> JsResult<J> {
        let js = self.js;
        let owner = js.get(input, "owner")?;
        let value = js.get(input, "value")?;
        let definition = js.get(input, "definition")?;
        let schema = js.get(input, "schema")?;
        let provenance = freeze(
            js,
            overlay(js, js.get(input, "provenance")?, &[("storedAt", stored_at.clone())])?,
        )?;
        let expires_at = self.number(&stored_at)? + self.limit("ttlMs")?;
        freeze(
            js,
            js.record(&[
                ("owner", owner),
                ("value", value),
                ("bytes", js.number(bytes)),
                ("definition", definition),
                ("schema", schema),
                ("provenance", provenance),
                ("expiresAt", js.number(expires_at)),
            ])?,
        )
    }

    fn load(&self, handle: J::Value, owner: J::Value, current: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.truthy(&self.get("closed")?) {
            return self.unavailable("closed");
        }
        let entry = js.call(&self.entries, "get", std::slice::from_ref(&handle))?;
        if js.is_undefined(&entry) || !js.equal(&js.get(&entry, "owner")?, &owner) {
            return self.unavailable("unknown");
        }
        if self.expired(&entry, self.number(&self.now()?)?)? {
            self.remove(handle, &entry)?;
            return self.unavailable("expired");
        }
        let tool = js.get(&js.get(&entry, "provenance")?, "toolName")?;
        let new_definition = js.invoke(current, &js.undefined(), &[tool])?;
        if !js.equal(&new_definition, &js.get(&entry, "definition")?) {
            return self.unavailable("stale");
        }
        js.record(&[
            ("kind", js.string("found")),
            ("value", js.get(&entry, "value")?),
            ("schema", js.get(&entry, "schema")?),
            ("provenance", js.get(&entry, "provenance")?),
        ])
    }

    fn release(&self, handle: J::Value, owner: J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = js.call(&self.entries, "get", std::slice::from_ref(&handle))?;
        if js.is_undefined(&entry) || !js.equal(&js.get(&entry, "owner")?, &owner) {
            return Ok(js.boolean(false));
        }
        self.remove(handle, &entry)?;
        Ok(js.boolean(true))
    }

    fn close(&self) -> JsResult<J> {
        let js = self.js;
        self.set("closed", &js.boolean(true))?;
        js.call(&self.entries, "clear", &[])?;
        self.set("totalBytes", &js.number(0.0))?;
        Ok(js.undefined())
    }

    fn expired(&self, entry: &J::Value, now: f64) -> JsResult<J, bool> {
        Ok(program_results::expired(
            now,
            self.number(&self.js.get(entry, "expiresAt")?)?,
        ))
    }

    fn evict_expired(&self) -> JsResult<J, ()> {
        let js = self.js;
        let now = self.number(&self.now()?)?;
        let iter = js.call(&self.entries, "entries", &[])?;
        loop {
            let item = js.call(&iter, "next", &[])?;
            if js.truthy(&js.get(&item, "done")?) {
                return Ok(());
            }
            let pair = js.get(&item, "value")?;
            let entry = js.get(&pair, "1")?;
            if self.expired(&entry, now)? {
                self.remove(js.get(&pair, "0")?, &entry)?;
            }
        }
    }

    fn remove(&self, handle: J::Value, entry: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        js.call(&self.entries, "delete", &[handle])?;
        let total = self.number(&self.get("totalBytes")?)? - self.number(&js.get(entry, "bytes")?)?;
        self.set("totalBytes", &js.number(total))
    }
}
