use super::{Js, JsResult, Type, handles::Handles, leaf_effect as effect};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let input = js.get(args, "1")?;
    if operation == "freeze" {
        let cloned = js.global_call("structuredClone", &[input])?;
        let frozen = js.invoke(&js.get(args, "2")?, &js.undefined(), &[cloned])?;
        return js.invoke(&js.get(args, "3")?, &js.undefined(), &[frozen]);
    }
    let output = js.text(&js.get(args, "2")?).unwrap_or_default();
    let state = Message {
        js,
        handles: Rc::new(RefCell::new(Handles::new(js)?)),
        freeze: js.get(args, "3")?,
        id: js.get(args, "4")?,
    };
    let handle = state.put(input)?;
    let result = effect::leaf(js, &operation, &handle, |name, input| state.host(name, &input))?;
    if output == "handle" {
        Ok(state.get(&result))
    } else {
        effect::decode(js, &result)
    }
}

/// Keep Array.some and content.map observable while evaluating both
/// modality probes inside the admitting runtime, without a facade round trip.
pub(super) fn modality_probe<J: Js>(js: J, image: bool) -> JsResult<J> {
    let action = if image { "hasImage" } else { "hasDocument" };
    js.function(move |[message, _, _]| {
        let content = js.get_static(&message, "content")?;
        let state = Message {
            js,
            handles: Rc::new(RefCell::new(Handles::new(js)?)),
            freeze: js.undefined(),
            id: js.undefined(),
        };
        let handle = state.put(content)?;
        let result = effect::leaf(js, action, &handle, |name, input| state.host(name, &input))?;
        effect::decode(js, &result)
    })
}

struct Message<J: Js> {
    js: J,
    handles: Rc<RefCell<Handles<J>>>,
    freeze: J::Value,
    id: J::Value,
}

impl<J: Js> Message<J> {
    fn put(&self, value: J::Value) -> JsResult<J, Value> {
        self.handles.borrow_mut().put(value)
    }

    fn get(&self, value: &Value) -> J::Value {
        self.handles.borrow().get(value)
    }

    fn host(&self, name: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let result = match name {
            "elements" => return self.elements(self.get(input)),
            "array" => js.array(&self.refs(input))?,
            "copyArray" => js.call_static(&js.global_value("Array")?, "from", &[self.get(input)])?,
            "field" | "tag" => return self.field(name, input),
            "optionalString" | "string" => {
                let value = self.get(input);
                if name == "optionalString" && js.nullish(&value) {
                    return Ok(Value::Null);
                }
                return effect::encode(js, js.call_static(&js.string(""), "concat", &[value])?);
            }
            "shape" => self.fields(input)?,
            "prefix" | "patch" => self.layered(input, name == "prefix")?,
            "spread" => {
                let result = js.object()?;
                js.spread(&result, self.get(input))?;
                result
            }
            "freeze" => js.invoke(&self.freeze, &js.undefined(), &[self.get(input)])?,
            "randomId" => return effect::encode(js, js.invoke(&self.id, &js.undefined(), &[])?),
            _ => return Err(js.error("Error", "Unknown Core message effect")),
        };
        self.put(result)
    }

    fn layered(&self, input: &Value, prefix: bool) -> JsResult<J> {
        let js = self.js;
        let base = self.get(input.get(0).unwrap_or(&Value::Null));
        let fields = self.fields(input.get(1).unwrap_or(&Value::Null))?;
        let target = js.object()?;
        let layers = if prefix { [fields, base] } else { [base, fields] };
        for layer in layers {
            js.spread(&target, layer)?;
        }
        Ok(target)
    }

    fn elements(&self, items: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let handles = Rc::clone(&self.handles);
        let put = js.function(move |[value, _, _]| {
            let id = handles.borrow_mut().put(value)?;
            effect::decode(js, &id)
        })?;
        effect::encode(js, js.call_static(&items, "map", &[put])?)
    }

    fn refs(&self, input: &Value) -> Vec<J::Value> {
        input
            .as_array()
            .into_iter()
            .flatten()
            .map(|value| self.get(value))
            .collect()
    }

    fn field(&self, name: &str, input: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let source = self.get(input.get(0).unwrap_or(&Value::Null));
        let key = input.get(1).and_then(Value::as_str).unwrap_or_default();
        let value = js.get(&source, key)?;
        if name == "field" {
            self.put(value)
        } else if js.type_of(&value) == Type::String {
            effect::encode(js, value)
        } else {
            Ok(Value::Null)
        }
    }

    fn fields(&self, input: &Value) -> JsResult<J> {
        let js = self.js;
        let values: JsResult<J, Vec<_>> = input
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, value)| {
                let value = if value.is_number() {
                    self.get(value)
                } else {
                    effect::decode(js, value)?
                };
                js.array(&[js.string(key), value])
            })
            .collect();
        js.call_static(&js.global_value("Object")?, "fromEntries", &[js.array(&values?)?])
    }
}
