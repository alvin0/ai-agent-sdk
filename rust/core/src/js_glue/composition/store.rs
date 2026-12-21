use super::{from_host, policy, scalar, to_host};
use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    session::{freeze, property},
};
use serde_json::{Value, json};

pub(in crate::js_glue) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let owner = js.get(args, "0")?;
    let store = Store {
        js,
        state: js.record(&[
            ("owner", owner.clone()),
            ("resource", js.get(args, "1")?),
            ("staging", js.get(args, "2")?),
            ("hooks", js.get(args, "4")?),
            ("dependencies", js.get(args, "5")?),
            ("entries", js.new_instance("Map", &[])?),
            ("ordinals", js.new_instance("WeakMap", &[])?),
        ])?,
    };
    if let Err(error) = store.initialize(&js.get(args, "3")?) {
        js.caught(error)?;
        return Err(js.throw(js.construct(&store.dependency("DeliveryDataError")?, &[])?));
    }
    for name in [
        "isClosed",
        "batchEnvelopeBytes",
        "hasBatchBacklog",
        "underPressure",
        "hasNoBacklog",
        "contains",
        "admitEvent",
        "admitRecord",
        "activeEntries",
        "unprotectedEntries",
        "runEntries",
        "stats",
        "snapshot",
        "protect",
        "unprotect",
        "remove",
        "seal",
    ] {
        let method = callback_with(js, &store.state, move |js, state, args| {
            Store { js, state }.method(name, args)
        })?;
        let kind = if matches!(name, "isClosed" | "batchEnvelopeBytes") {
            "get"
        } else {
            "value"
        };
        property(js, &owner, name, (kind, method))?;
    }
    Ok(js.undefined())
}

struct Store<J: Js> {
    js: J,
    state: J::Value,
}

impl<J: Js> Store<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.state, key)
    }

    fn dependency(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.get("dependencies")?, name)
    }

    fn hook(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.dependency(name)?, &self.js.undefined(), args)
    }

    fn call(&self, key: &str, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get(key)?, method, args)
    }

    fn initialize(&self, options: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let limits = policy(js, "queueLimits", &Value::Null, |_, field| {
            scalar(js, js.get(options, field.as_str().unwrap_or_default())?)
        })?;
        let retain = !js.equal(&js.get(&self.get("hooks")?, "retain")?, &js.boolean(false));
        let binding = js.construct(
            &self.dependency("CompositionQueue")?,
            &[js.string(&limits.to_string()), js.boolean(retain)],
        )?;
        js.set(&self.state, "binding", &binding)?;
        let owner = self.get("owner")?;
        if !retain {
            self.hook("retainLocalQueue", &[owner.clone(), binding])?;
        }
        for key in ["content", "maxBatchEvents", "maxBatchBytes"] {
            if let Some(value) = limits.get(key) {
                js.set(&owner, key, &to_host(js, value)?)?;
            }
        }
        Ok(())
    }

    fn apply(&self, method: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        js.parse(self.call("binding", "apply", &[js.string(method), js.stringify(input)?])?)
    }

    fn envelope(&self) -> JsResult<J> {
        let js = self.js;
        let existing = self.get("envelopeBytes")?;
        if !js.nullish(&existing) {
            return Ok(existing);
        }
        let bytes = self.hook("deliveryBatchEnvelopeBytes", &[self.get("resource")?])?;
        js.set(&self.state, "envelopeBytes", &bytes)?;
        Ok(bytes)
    }

    fn select(&self, method: &str, input: J::Value, frozen: bool) -> JsResult<J> {
        let js = self.js;
        let ids = self.apply(method, input)?;
        let rows = js
            .elements(&ids)?
            .into_iter()
            .map(|id| self.call("entries", "get", &[id]))
            .collect::<JsResult<J, Vec<_>>>()?;
        let rows = js.array(&rows)?;
        if frozen { freeze(js, rows) } else { Ok(rows) }
    }

    fn update(&self, method: &str, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let ids = js
            .elements(input)?
            .into_iter()
            .map(|row| self.call("ordinals", "get", &[row]))
            .collect::<JsResult<J, Vec<_>>>()?;
        self.apply(method, js.array(&ids)?)?;
        if method == "remove" {
            for id in ids.into_iter().filter(|id| !js.is_undefined(id)) {
                self.call("entries", "delete", &[id])?;
            }
        }
        Ok(js.undefined())
    }

    fn snapshot(&self) -> JsResult<J> {
        let js = self.js;
        let owner = self.get("owner")?;
        let snapshot = js.object()?;
        js.spread(&snapshot, js.call(&owner, "stats", &[])?)?;
        js.set(&snapshot, "entries", &js.call(&owner, "activeEntries", &[])?)?;
        freeze(js, snapshot)
    }

    fn admit(&self, kind: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let mut item = js.undefined();
        let mut admitted = js.undefined();
        let result = policy(js, "queueAdmit", &json!(kind), |operation, payload| match operation {
            "prepare" => self.prepare(kind, &input, &mut item),
            "eviction" => {
                self.evict(to_host(js, &payload)?)?;
                Ok(Value::Null)
            }
            "stage" => {
                admitted = self.stage(payload, &item)?;
                Ok(Value::Null)
            }
            _ => from_host(js, self.apply(operation, to_host(js, &payload)?)?),
        })?;
        let outcome = to_host(js, &result)?;
        if let Some(entry) = result.get("entry") {
            if js.is_undefined(&admitted) {
                admitted = self.resolve_entry(entry, &item)?;
            }
            js.set(&outcome, "entry", &admitted)?;
        }
        freeze(js, outcome)
    }

    fn resolve_entry(&self, entry: &Value, item: &J::Value) -> JsResult<J> {
        let js = self.js;
        let id = to_host(js, entry.get("ordinal").unwrap_or(&Value::Null))?;
        let existing = self.call("entries", "get", &[id])?;
        if js.is_undefined(&existing) {
            self.entry(entry, item)
        } else {
            Ok(existing)
        }
    }

    fn prepare(&self, kind: &str, input: &J::Value, item: &mut J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let (id, run_id, sequence, priority, bytes) = if kind == "event" {
            let content = js.get(&self.get("owner")?, "content")?;
            *item = self.hook("prepareDeliveryEvent", &[input.clone(), self.get("resource")?, content])?;
            (
                js.get(item, "eventId")?,
                js.get(&js.get(item, "correlation")?, "runId")?,
                js.get(item, "sequence")?,
                js.get(item, "priority")?,
                self.hook("preparedEventBytes", std::slice::from_ref(item))?,
            )
        } else {
            *item = input.clone();
            let bytes = self.hook("preparedTerminalBytes", std::slice::from_ref(input))?;
            (
                js.get(item, "runId")?,
                js.get(item, "runId")?,
                js.undefined(),
                js.string("critical"),
                bytes,
            )
        };
        from_host(
            js,
            js.record(&[
                ("kind", js.string(kind)),
                ("id", id),
                ("runId", run_id),
                ("sequence", sequence),
                ("priority", priority),
                ("bytes", bytes),
                ("envelope", self.envelope()?),
            ])?,
        )
    }

    fn entry(&self, metadata: &Value, item: &J::Value) -> JsResult<J> {
        let entry = to_host(self.js, metadata)?;
        self.js.set(&entry, "item", item)?;
        freeze(self.js, entry)
    }

    fn stage(&self, data: Value, item: &J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = self.entry(data.get("entry").unwrap_or(&Value::Null), item)?;
        if data.get("retained").is_some_and(|value| *value == true) {
            let ordinal = js.get(&entry, "ordinal")?;
            self.call("entries", "set", &[ordinal.clone(), entry.clone()])?;
            self.call("ordinals", "set", &[entry.clone(), ordinal])?;
        }
        self.call("staging", "stage", std::slice::from_ref(item))?;
        Ok(entry)
    }

    fn evict(&self, id: J::Value) -> JsResult<J, ()> {
        let entry = self.call("entries", "get", std::slice::from_ref(&id))?;
        self.call("entries", "delete", &[id])?;
        if let Err(error) = self.js.opt_call(&self.get("hooks")?, "onEvict", &[entry]) {
            self.js.caught(error)?;
        }
        Ok(())
    }

    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let arg = |index| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        match name {
            "isClosed" => self.apply("closed", js.null()),
            "batchEnvelopeBytes" => self.envelope(),
            "underPressure" => self.apply(name, arg(0)),
            "contains" => self.apply(name, self.call("ordinals", "get", &[arg(0)])?),
            "admitEvent" => self.admit("event", arg(0)),
            "admitRecord" => self.admit("run-record", arg(0)),
            "activeEntries" => self.select("active", arg(0), true),
            "unprotectedEntries" => self.select("unprotected", arg(0), false),
            "runEntries" => self.select("run", js.array(&[arg(0), arg(1)])?, true),
            "stats" => freeze(js, self.apply("stats", js.null())?),
            "snapshot" => self.snapshot(),
            "protect" | "unprotect" | "remove" => self.update(name, &arg(0)),
            "seal" => {
                self.apply("seal", js.null())?;
                self.call("staging", "seal", &[])
            }
            _ => self.apply(name, js.null()),
        }
    }
}
