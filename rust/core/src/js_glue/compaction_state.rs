//! Compaction pressure state. The native binding keeps one live state object;
//! under WASM only a JavaScript copy of the state is kept between calls, so
//! unmanaged hosts need no finalizer.

use super::{Js, JsResult};

/// Each method of the state binding with the number of arguments it takes.
const METHODS: [(&str, usize); 9] = [
    ("consumePressureCooldown", 0),
    ("beginPressure", 0),
    ("setPressureBackoff", 1),
    ("finishPressure", 2),
    ("failPressure", 0),
    ("isOverflowTurn", 1),
    ("resetOverflowTurn", 1),
    ("allowOverflow", 1),
    ("completeOverflow", 0),
];

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let hooks = js.get_static(args, "0")?;
    let runtime = js.call(&hooks, "requireRustRuntime", &[])?;
    let binding = js.get_static(&runtime, "CompactionState")?;
    let backend = js.call(&hooks, "rustRuntimeBackend", &[])?;
    if js.text(&backend).as_deref() == Some("native") {
        return js.construct(&binding, &[]);
    }
    let data = js.array(&[binding, js.object()?])?;
    let state = js.object()?;
    for (index, (name, arity)) in METHODS.into_iter().enumerate() {
        let method = js.shared(("pressure-state", index), || {
            js.function(move |[data, a, b]| {
                let [binding, store] = js.read_slots(&data, ["0", "1"])?;
                Scoped { js, binding, store }.call(name, [a, b].get(..arity).unwrap_or_default())
            })
        })?;
        let call = js.bind_private(&method, &[js.undefined(), data.clone()])?;
        js.set(&state, name, &call)?;
    }
    Ok(state)
}

struct Scoped<J: Js> {
    js: J,
    binding: J::Value,
    store: J::Value,
}

impl<J: Js> Scoped<J> {
    /// Restore the saved state into a fresh binding, run one method, save, and free.
    fn call(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        let instance = self.js.construct(&self.binding, &[])?;
        let result = self.run(&instance, name, args);
        self.js.opt_call(&instance, "free", &[])?;
        result
    }

    fn run(&self, instance: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let save = js.get_static(instance, "state")?;
        let restore = js.get_static(instance, "restoreState")?;
        if !js.truthy(&save) || !js.truthy(&restore) {
            return Err(js.error("Error", "Missing Core Rust WASM state bindings"));
        }
        let saved = js.get_static(&self.store, "saved")?;
        if !js.is_undefined(&saved) {
            js.invoke(&restore, instance, &[saved])?;
        }
        let result = js.call(instance, name, args)?;
        js.set_static(&self.store, "saved", &js.invoke(&save, instance, &[])?)?;
        Ok(result)
    }
}
