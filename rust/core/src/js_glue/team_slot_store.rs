//! Team slots: Rust owns order and slot allocation, the host map keeps the
//! live keys and values each slot stands for.

use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.elements(&js.get_static(args, "2")?)?;
    let at = |index: usize| input.get(index).cloned().unwrap_or_else(|| js.undefined());
    let slots = Slots::of(js, &js.get_static(args, "3")?, &js.get_static(args, "1")?)?;
    match method.as_str() {
        "size" => js.get_static(&slots.values, "size"),
        "has" => js.call(&slots.ids, "has", &[at(0)]),
        "get" => {
            let slot = js.call(&slots.ids, "get", &[at(0)])?;
            let entry = js.call(&slots.values, "get", &[slot])?;
            if js.nullish(&entry) {
                Ok(js.undefined())
            } else {
                js.get_static(&entry, "value")
            }
        }
        "set" => {
            let order = slots.order()?;
            js.call(&order, "insert", &[slots.store(at(0), at(1))?])
        }
        "retain" => {
            let order = slots.order()?;
            let oldest = js.call(&order, "retain", &[slots.store(at(0), at(1))?, at(2)])?;
            if js.numeric(&oldest) == Some(0.0) {
                Ok(js.undefined())
            } else {
                js.get_static(&slots.remove(oldest)?, "key")
            }
        }
        "delete" => slots.delete(at(0)),
        "keys" => slots.each("slots", &[], |slot| {
            js.get_static(&js.call(&slots.values, "get", &[slot])?, "key")
        }),
        "drain" => slots.each("drain", &[at(0)], |slot| slots.remove(slot)),
        "clear" => {
            let order = slots.current()?;
            if !js.nullish(&order) {
                js.call(&order, "clear", &[])?;
            }
            js.call(&slots.ids, "clear", &[])?;
            js.call(&slots.values, "clear", &[])
        }
        _ => Err(js.error("TypeError", "Unknown team slots method")),
    }
}

struct Slots<J: Js> {
    js: J,
    hooks: J::Value,
    state: J::Value,
    ids: J::Value,
    values: J::Value,
}

impl<J: Js> Slots<J> {
    /// The owner's state, created on first use.
    fn of(js: J, hooks: &J::Value, owner: &J::Value) -> JsResult<J, Self> {
        let mut states = js.get_static(hooks, "states")?;
        if js.is_undefined(&states) {
            states = js.new_instance("WeakMap", &[])?;
            js.set_static(hooks, "states", &states)?;
        }
        let mut state = js.call(&states, "get", std::slice::from_ref(owner))?;
        if js.is_undefined(&state) {
            state = js.record(&[
                ("ids", js.new_instance("Map", &[])?),
                ("values", js.new_instance("Map", &[])?),
            ])?;
            js.call(&states, "set", &[owner.clone(), state.clone()])?;
        }
        let ids = js.get_static(&state, "ids")?;
        let values = js.get_static(&state, "values")?;
        Ok(Self {
            js,
            hooks: hooks.clone(),
            state,
            ids,
            values,
        })
    }

    fn current(&self) -> JsResult<J> {
        self.js.get_static(&self.state, "order")
    }

    fn order(&self) -> JsResult<J> {
        let js = self.js;
        let order = self.current()?;
        if !js.is_undefined(&order) {
            return Ok(order);
        }
        let runtime = js.call(&self.hooks, "requireTeamRuntime", &[])?;
        let order = js.construct(&js.get_static(&runtime, "TeamOrderedSlots")?, &[])?;
        js.set_static(&self.state, "order", &order)?;
        Ok(order)
    }

    fn store(&self, key: J::Value, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let existing = js.call(&self.ids, "get", std::slice::from_ref(&key))?;
        let slot = if js.nullish(&existing) {
            js.call(&self.order()?, "allocate", &[])?
        } else {
            existing
        };
        js.call(&self.ids, "set", &[key.clone(), slot.clone()])?;
        js.call(
            &self.values,
            "set",
            &[slot.clone(), js.record(&[("key", key), ("value", value)])?],
        )?;
        Ok(slot)
    }

    fn remove(&self, slot: J::Value) -> JsResult<J> {
        let js = self.js;
        let entry = js.call(&self.values, "get", std::slice::from_ref(&slot))?;
        js.call(&self.ids, "delete", &[js.get_static(&entry, "key")?])?;
        js.call(&self.values, "delete", &[slot])?;
        Ok(entry)
    }

    fn delete(&self, key: J::Value) -> JsResult<J> {
        let js = self.js;
        let slot = js.call(&self.ids, "get", &[key])?;
        let order = self.current()?;
        if !js.is_undefined(&slot)
            && !js.nullish(&order)
            && js.truthy(&js.call(&order, "remove", std::slice::from_ref(&slot))?)
        {
            self.remove(slot)?;
        }
        Ok(js.undefined())
    }

    /// Map each slot the order yields for `method` into a new array.
    fn each(&self, method: &str, args: &[J::Value], map: impl Fn(J::Value) -> JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let order = self.current()?;
        if js.nullish(&order) {
            return js.array(&[]);
        }
        let slots = js.call(&order, method, args)?;
        let slots = js.call(&js.global_value("Array")?, "from", &[slots])?;
        let mapped = js
            .elements(&slots)?
            .into_iter()
            .map(map)
            .collect::<Result<Vec<_>, _>>()?;
        js.array(&mapped)
    }
}
