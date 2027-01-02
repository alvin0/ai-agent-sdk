mod change;
mod config;
mod objective;
use crate::memory::records::prompt;

use super::memory_capacity::{self, Operation};
use super::{
    Js, JsResult, Type,
    callback::{bind_callback, bind_methods},
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
struct Records<J: Js> {
    capacity: Rc<RefCell<crate::memory::MemoryCapacity>>,
    js: J,
    state: J::Value,
    api: J::Value,
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let name = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let value = js.get_static(args, "1")?;
    let api = js.get_static(args, "2")?;
    match name.as_str() {
        "config" => config::resolve(js, &value),
        "limits" => config::limits(js, &value),
        "seed" => seed_field(js, &value, &js.text(&api).unwrap_or_default()),
        "admit" => admit(js, &api, &value),
        "create" => create(js, value, api),
        "fromSnapshot" => from_snapshot(js, &value, &api),
        _ => Err(js.error("TypeError", "Unknown memory record operation")),
    }
}

/// `AgentMemory.fromSnapshot(snapshot, limits)`: admit the snapshot, then restore it into empty memory.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn from_snapshot<J: Js>(js: J, class: &J::Value, args: &J::Value) -> JsResult<J> {
    let [snapshot, limits, hooks] = [
        js.get_static(args, "0")?,
        js.get_static(args, "1")?,
        js.get_static(args, "2")?,
    ];
    js.call_static(&hooks, "admitMemorySnapshot", std::slice::from_ref(&snapshot))?;
    let memory = js.construct(class, &[js.array(&[])?, limits])?;
    js.call_static(&js.get_static(&memory, "records")?, "restore", &[snapshot])?;
    Ok(memory)
}

fn create<J: Js>(js: J, binding: J::Value, api: J::Value) -> JsResult<J> {
    let [limits, owner] = js.read_slots(&binding, ["limits", "owner"])?;
    let capacity = Rc::new(RefCell::new(memory_capacity::create(js, &limits)?));
    let state = js.record_static(&[
        ("records", js.new_instance("Map", &[])?),
        ("explicit", js.boolean(false)),
        ("revision", js.number(0.0)),
        ("limits", limits),
        ("owner", owner),
    ])?;
    bind_methods(
        js,
        (&api, &state),
        &[
            "store", "restore", "rebind", "forget", "items", "snapshot", "capture", "rewrite", "render",
        ],
        move |api, state, name, args| {
            Records {
                js,
                state,
                api,
                capacity: Rc::clone(&capacity),
            }
            .method(name, &args)
        },
    )
}

impl<J: Js> Records<J> {
    fn transfer(&self) -> JsResult<J> {
        let js = self.js;
        let limits = self.get("limits")?;
        let snapshot = self.snapshot(self.items()?)?;
        let next = self.capacity(Operation::NextId, &[])?;
        for field in ["maxItems", "maxItemChars", "maxStoredChars"] {
            let limit = js.numeric(&js.get_static(&limits, field)?);
            if !limit.is_some_and(crate::accounting::is_safe_integer) {
                return js.object();
            }
        }
        let config = js.object()?;
        js.spread(&config, limits)?;
        js.set_static(
            &config,
            "maxInjectedChars",
            &js.number(f64::from(crate::memory::config::DEFAULT_INJECTED)),
        )?;
        js.set_static(&config, "autoCaptureObjective", &js.boolean(false))?;
        js.record_static(&[("config", config), ("restored", snapshot), ("nextId", next)])
    }

    fn method(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let value = || args.first().cloned().unwrap_or_else(|| js.undefined());
        match name {
            "store" => self.change("memoryRecord", &[("source", value())]),
            "restore" => self.restore(value()),
            "rebind" => {
                js.set_static(&self.state, "owner", &value())?;
                Ok(js.undefined())
            }
            "forget" => self.forget(value()),
            "items" => self.items(),
            "snapshot" if js.equal(&value(), &js.boolean(true)) => self.transfer(),
            "snapshot" => self.snapshot(self.js.call_static(&self.get("owner")?, "items", &[])?),
            "capture" => self.change("memoryCaptureObjective", &[("message", value())]),
            "rewrite" => {
                let message = args.get(1).cloned().unwrap_or_else(|| js.undefined());
                self.change(
                    "memoryRewriteObjective",
                    &[("originals", value()), ("message", message), ("cursor", js.number(0.0))],
                )?;
                Ok(js.undefined())
            }
            "render" => self.api("renderMemory", &[self.get("records")?, value()]),
            _ => Err(js.error("TypeError", "Unknown memory record method")),
        }
    }

    fn get(&self, name: &str) -> JsResult<J> {
        self.js.get(&self.state, name)
    }

    fn set(&self, name: &str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set(&self.state, name, value)
    }

    fn api(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn map(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.get("records")?, name, args)
    }

    fn capacity(&self, operation: Operation, args: &[J::Value]) -> JsResult<J> {
        memory_capacity::apply(self.js, &self.capacity, operation, args)
    }

    fn revised(&self) -> JsResult<J> {
        let js = self.js;
        self.set(
            "revision",
            &js.number(js.numeric(&self.get("revision")?).unwrap_or_default() + 1.0),
        )?;
        Ok(js.undefined())
    }

    fn items(&self) -> JsResult<J> {
        let js = self.js;
        freeze(
            js,
            js.call_static(&js.global_value("Array")?, "from", &[self.map("values", &[])?])?,
        )
    }

    fn snapshot(&self, rows: J::Value) -> JsResult<J> {
        let js = self.js;
        let copy = js.function(move |[item, _, _]| freeze(js, js.global_call("structuredClone", &[item])?))?;
        let items = freeze(js, js.call_static(&rows, "map", &[copy])?)?;
        let output = js.record_static(&[("version", js.number(f64::from(prompt::VERSION))), ("items", items)])?;
        if js.truthy(&self.get("explicit")?) {
            js.define(&output, "explicitOriginalObjective", &js.boolean(true))?;
        }
        freeze(js, output)
    }

    fn forget(&self, id: J::Value) -> JsResult<J> {
        let js = self.js;
        let records = self.clone();
        let state = js.record_static(&[("id", id.clone())])?;
        let effect = bind_callback(js, &state, move |[state, kind, payload]| {
            let kind = js.text(&kind).unwrap_or_default();
            records.forget_effect(&state, &kind, payload)
        })?;
        self.api("agentPolicy", &[js.string("memoryForget"), id, effect])
    }

    fn forget_effect(&self, state: &J::Value, kind: &str, payload: J::Value) -> JsResult<J> {
        let js = self.js;
        let id = js.get_static(state, "id")?;
        match kind {
            "lookup" => {
                let prior = self.map("get", &[id])?;
                js.set_static(state, "prior", &prior)?;
                Ok(if js.is_undefined(&prior) {
                    js.null()
                } else {
                    js.boolean(true)
                })
            }
            "remove" => {
                let content = js.get_static(&js.get_static(state, "prior")?, "content")?;
                self.capacity(Operation::Forget, &[js.get_static(&content, "length")?])?;
                self.map("delete", &[id])?;
                self.revised()
            }
            "explicit" => {
                self.set("explicit", &payload)?;
                Ok(js.undefined())
            }
            _ => Err(js.error("Error", "Unexpected memory removal effect")),
        }
    }
}

fn admit<J: Js>(js: J, api: &J::Value, snapshot: &J::Value) -> JsResult<J> {
    let effect = bind_callback(js, snapshot, move |[snapshot, kind, _]| {
        let result = match js.text(&kind).as_deref() {
            Some("object") => js.boolean(js.type_of(&snapshot) == Type::Object),
            Some("version") => {
                let value = js.get_static(&snapshot, "version")?;
                js.numeric(&value)
                    .map_or_else(|| js.null(), |version| js.number(version))
            }
            Some("items") => js.boolean(js.is_array(&js.get_static(&snapshot, "items")?)?),
            Some("markerPresent") => {
                js.boolean(!js.is_undefined(&js.get_static(&snapshot, "explicitOriginalObjective")?))
            }
            Some("markerTrue") => js.boolean(js.equal(
                &js.get_static(&snapshot, "explicitOriginalObjective")?,
                &js.boolean(true),
            )),
            Some("marker") => js.boolean(js.truthy(&js.get_static(&snapshot, "explicitOriginalObjective")?)),
            Some("declaresObjective") => return declares_objective(js, &snapshot),
            _ => return Err(js.error("Error", "Unexpected memory snapshot effect")),
        };
        Ok(result)
    })?;
    js.call_static(
        api,
        "agentPolicy",
        &[js.string("memorySnapshotAdmission"), js.null(), effect],
    )?;
    Ok(js.undefined())
}

fn declares_objective<J: Js>(js: J, snapshot: &J::Value) -> JsResult<J> {
    let matched = js.function(move |[item, _, _]| {
        let id = js.text(&js.opt_get_static(&item, "id")?);
        Ok(js.boolean(prompt::declares_objective(id.as_deref(), || {
            Ok::<_, J::Error>(js.equal(&js.get_static(&item, "kind")?, &js.string("objective")))
        })?))
    })?;
    js.call_static(&js.get_static(snapshot, "items")?, "some", &[matched])
}

fn string_or_null<J: Js>(js: J, value: J::Value) -> J::Value {
    if js.type_of(&value) == Type::String {
        value
    } else {
        js.null()
    }
}

pub(super) fn validate_seed<J: Js>(js: J, source: &J::Value) -> JsResult<J, ()> {
    use crate::js_glue::sync_policy;
    sync_policy::agent(js, "memorySeedValidate", &serde_json::Value::Null, |name, _| {
        sync_policy::encode(js, seed_field(js, source, name)?)
    })?;
    Ok(())
}

/// Read only the three fields of a seed. Items of an earlier run can
/// carry timestamps and application properties unrelated to memory.
pub(super) fn capture_seed<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    validate_seed(js, source)?;
    let id = js.get_static(source, "id")?;
    let content = js.get_static(source, "content")?;
    let kind = js.get_static(source, "kind")?;
    js.record_static(&[("id", id), ("content", content), ("kind", kind)])
}

fn seed_field<J: Js>(js: J, source: &J::Value, name: &str) -> JsResult<J> {
    match name {
        "hasId" => Ok(js.boolean(!js.is_undefined(&js.get_static(source, "id")?))),
        "id" | "kind" | "content" => Ok(string_or_null(js, js.get(source, name)?)),
        "idDisplay" => js.global_call("String", &[js.get_static(source, "id")?]),
        "kindDisplay" => js.global_call("String", &[js.get_static(source, "kind")?]),
        _ => Err(js.error("Error", &format!("Unexpected memory seed effect '{name}'"))),
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Object")?, "freeze", &[value])
}
