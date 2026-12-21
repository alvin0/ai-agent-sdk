//! Publish only complete graphs. The identity map preserves cycles and aliases.
use super::{Js, JsResult, Type};

pub(super) fn detach<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get_static(args, "0")?;
    let mut graph = Graph {
        js,
        detached: js.get_static(args, "1")?,
        kind: js.get_static(args, "3")?,
        copies: js.new_instance("Map", &[])?,
        order: Vec::new(),
        object: js.global_value("Object")?,
    };
    if let Some(output) = graph.copy(&input, 1)? {
        for copy in graph.order {
            js.call_static(&graph.detached, "add", &[js.freeze_object(copy)?])?;
        }
        return Ok(output);
    }
    let scalar = js.type_of(&input) != Type::Object;
    let cloned = js.global_call("structuredClone", &[input])?;
    if scalar {
        Ok(cloned)
    } else {
        js.invoke(&js.get_static(args, "2")?, &js.undefined(), &[cloned])
    }
}

struct Graph<J: Js> {
    js: J,
    detached: J::Value,
    kind: J::Value,
    copies: J::Value,
    order: Vec<J::Value>,
    object: J::Value,
}
impl<J: Js> Graph<J> {
    fn copy(&mut self, value: &J::Value, depth: u32) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let arg = std::slice::from_ref(value);
        match js.type_of(value) {
            Type::Function => return Ok(None),
            Type::Other if js.equal(&js.invoke(&self.kind, &js.undefined(), arg)?, &js.string("symbol")) => {
                return Ok(None);
            }
            Type::Object => {}
            _ => return Ok(Some(value.clone())),
        }
        if js.truthy(&js.call_static(&self.detached, "has", arg)?) {
            return Ok(Some(value.clone()));
        }
        let prior = js.call_static(&self.copies, "get", arg)?;
        if !js.is_undefined(&prior) {
            return Ok(Some(prior));
        }
        if crate::json_graph(1, 0, depth) == 0 {
            return Ok(None);
        }
        let proto = js.call_static(&self.object, "getPrototypeOf", arg)?;
        let array = js.is_array(value)?;
        let ctor = if array {
            js.global_value("Array")?
        } else {
            self.object.clone()
        };
        if (array || !js.nullish(&proto)) && !js.equal(&proto, &js.get_static(&ctor, "prototype")?) {
            return Ok(None);
        }
        let keys = js.call_static(&self.object, "keys", arg)?;
        let output = if array {
            if !js.equal(&js.get_static(&keys, "length")?, &js.get_static(value, "length")?) {
                return Ok(None);
            }
            js.new_instance("Array", &[js.get_static(value, "length")?])?
        } else {
            js.object()?
        };
        js.call_static(&self.copies, "set", &[value.clone(), output.clone()])?;
        self.order.push(output.clone());
        if array {
            self.array(value, depth, output)
        } else {
            self.properties(value, depth, (keys, output))
        }
    }
    fn array(&mut self, value: &J::Value, depth: u32, output: J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let mut index = 0;
        while f64::from(index) < js.numeric(&js.get_static(value, "length")?).unwrap_or_default() {
            let key = index.to_string();
            let Some(item) = self.copy(&js.get(value, &key)?, depth + 1)? else {
                return Ok(None);
            };
            js.set(&output, &key, &item)?;
            index += 1;
        }
        Ok(Some(output))
    }
    fn properties(
        &mut self,
        value: &J::Value,
        depth: u32,
        (keys, output): (J::Value, J::Value),
    ) -> JsResult<J, Option<J::Value>> {
        let js = self.js;

        let reflect = js.global_value("Reflect")?;
        for key in js.elements(&keys)? {
            let source = js.call_static(&reflect, "get", &[value.clone(), key.clone()])?;
            let Some(item) = self.copy(&source, depth + 1)? else {
                return Ok(None);
            };
            if js.equal(&key, &js.string("__proto__")) {
                let desc = js.record_static(&[
                    ("value", item),
                    ("enumerable", js.boolean(true)),
                    ("writable", js.boolean(true)),
                    ("configurable", js.boolean(true)),
                ])?;
                js.call_static(&self.object, "defineProperty", &[output.clone(), key, desc])?;
            } else {
                js.call_static(&reflect, "set", &[output.clone(), key, item])?;
            }
        }

        Ok(Some(output))
    }
}
