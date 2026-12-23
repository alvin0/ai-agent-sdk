//! Comparison projection for lifecycle updates. Retain opaque values with
//! the original run. Use JS property keys even for lone surrogates and
//! define entries as data, including the literal key "__proto__".
use super::{Js, JsResult, Type};
use std::slice::from_ref;

fn number<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.numeric(&value) == Some(0.0) && js.numeric(&value).is_some_and(f64::is_sign_negative) {
        return Ok(js.string("-0"));
    }
    js.invoke(&js.global_value("String")?, &js.undefined(), &[value])
}

enum Frame<V> {
    Visit(V),
    Read(V, V),
    Finish {
        keys: Vec<V>,
        array: bool,
        plain_null: bool,
        source: V,
    },
}

struct Projection<J: Js> {
    js: J,
    object: J::Value,
    ancestors: J::Value,
    stack: Vec<Frame<J::Value>>,
}
impl<J: Js> Projection<J> {
    fn scalar(&self, kind: &str, value: J::Value) -> JsResult<J> {
        self.js
            .record_static(&[("kind", self.js.string(kind)), ("value", value)])
    }
    fn opaque(&self, value: &J::Value, retain: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.record_static(&[
            ("kind", js.string("opaque")),
            ("handle", js.invoke(retain, &js.undefined(), from_ref(value))?),
        ])
    }
    fn visit(&mut self, value: J::Value, retain: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let row = match js.type_of(&value) {
            Type::Undefined => js.record_static(&[("kind", js.string("undefined"))])?,
            Type::Null => js.record_static(&[("kind", js.string("null"))])?,
            Type::Boolean => self.scalar("boolean", value.clone())?,
            Type::Number => self.scalar("number", number(js, value.clone())?)?,
            Type::String => self.scalar("string", value.clone())?,
            Type::Object => return self.object_row(value, retain),
            _ => self.opaque(&value, retain)?,
        };
        Ok(Some(row))
    }
    fn object_row(&mut self, value: J::Value, retain: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let object = &self.object;
        let ancestors = &self.ancestors;

        let proto = js.call_static(object, "getPrototypeOf", from_ref(&value))?;
        let date = js.get_static(&js.global_value("Date")?, "prototype")?;
        let array = js.is_array(&value)?;
        let plain_null = js.nullish(&proto);
        let row = if js.equal(&proto, &date) {
            let time = js.invoke(&js.get_static(&date, "getTime")?, &value, &[])?;
            self.scalar("date", number(js, time)?)?
        } else if array || plain_null || js.equal(&proto, &js.get_static(object, "prototype")?) {
            if js.truthy(&js.call_static(ancestors, "has", from_ref(&value))?) {
                return Err(js.error("TypeError", "invalid hook output"));
            }
            js.call_static(ancestors, "add", from_ref(&value))?;
            let keys = js.elements(&js.call_static(object, "keys", from_ref(&value))?)?;
            self.stack.push(Frame::Finish {
                keys: keys.clone(),
                array,
                plain_null,
                source: value.clone(),
            });
            for key in keys.into_iter().rev() {
                self.stack.push(Frame::Read(value.clone(), key));
            }
            return Ok(None);
        } else {
            self.opaque(&value, retain)?
        };
        Ok(Some(row))
    }
}
fn shape<J: Js>(js: J, root: &J::Value, retain: &J::Value) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let reflect = js.global_value("Reflect")?;
    let ancestors = js.new_instance("Set", &[])?;
    let mut projection = Projection {
        js,
        object: object.clone(),
        ancestors: ancestors.clone(),
        stack: vec![Frame::Visit(root.clone())],
    };
    let mut rows = Vec::new();
    while let Some(frame) = projection.stack.pop() {
        let value = match frame {
            Frame::Visit(value) => value,
            Frame::Read(parent, key) => js.call_static(&reflect, "get", &[parent, key])?,
            Frame::Finish {
                keys,
                array,
                plain_null,
                source,
            } => {
                js.call_static(&ancestors, "delete", from_ref(&source))?;
                let children = rows.split_off(rows.len() - keys.len());
                let pairs = keys
                    .into_iter()
                    .zip(children)
                    .map(|(k, v)| js.array(&[k, v]))
                    .collect::<JsResult<J, Vec<_>>>()?;
                let entries = js.call_static(&object, "fromEntries", &[js.array(&pairs)?])?;
                let row = if array {
                    js.record_static(&[
                        ("kind", js.string("array")),
                        ("length", js.get_static(&source, "length")?),
                        ("entries", entries),
                    ])?
                } else {
                    js.record_static(&[
                        ("kind", js.string("object")),
                        ("nullPrototype", js.boolean(plain_null)),
                        ("entries", entries),
                    ])?
                };
                rows.push(row);
                continue;
            }
        };
        if let Some(row) = projection.visit(value, retain)? {
            rows.push(row);
        }
    }
    rows.pop().ok_or_else(|| js.error("TypeError", "invalid hook output"))
}

pub(super) fn project<J: Js>(js: J, output: &J::Value, fields: &J::Value, retain: &J::Value) -> JsResult<J> {
    let result = js.object()?;
    if js.is_undefined(output) {
        return Ok(result);
    }
    if js.type_of(output) != Type::Object || js.is_array(output)? {
        return Err(js.error("TypeError", "invalid hook output"));
    }
    let object = js.global_value("Object")?;
    for key in js.elements(fields)? {
        if !js.truthy(&js.call_static(&object, "hasOwn", &[output.clone(), key.clone()])?) {
            continue;
        }
        let name = js.text(&key).unwrap_or_default();
        let value = js.get(output, &name)?;
        if js.is_undefined(&value) {
            continue;
        }
        let field = match name.as_str() {
            "updatedArgs" | "updatedResult" => {
                let blocks = name == "updatedResult";
                let data = if blocks {
                    js.invoke(&js.global_value("structuredClone")?, &js.undefined(), &[value])?
                } else {
                    value
                };
                js.stringify(data.clone())?;
                let handle = js.invoke(retain, &js.undefined(), from_ref(&data))?;
                let row = js.record_static(&[("handle", handle), ("shape", shape(js, &data, retain)?)])?;
                if blocks {
                    js.extend(&row, &[("blocks", data.clone())])?;
                }
                row
            }
            _ if matches!(js.type_of(&value), Type::String | Type::Boolean) => value,
            _ => js.null(),
        };
        js.set(&result, &name, &field)?;
    }
    Ok(result)
}
