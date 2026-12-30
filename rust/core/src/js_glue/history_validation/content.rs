use crate::js_glue::{Js, JsResult, Type, sync_policy};
use serde_json::{Value, json};

pub(super) fn validate<J: Js>(
    js: J,
    kind: &str,
    value: J::Value,
    (path, state): (&J::Value, &J::Value),
) -> JsResult<J, ()> {
    let mut values = Vec::new();
    let handles = js.new_instance("Map", &[])?;
    let input = json!({"kind": kind, "path": sync_policy::encode(js, path.clone())?});
    sync_policy::agent(js, "historyContent", &input, |op, payload| {
        let observed = match op {
            "root" => value.clone(),
            "coerce" => js.global_call("String", &[handle_value(js, &values, &payload)?])?,
            "field" | "item" => {
                let owner = handle_value(js, &values, payload.get(0).unwrap_or(&Value::Null))?;
                let key = payload.get(1).unwrap_or(&Value::Null);
                let field = if let Some(index) = key.as_u64() {
                    js.get(&owner, &index.to_string())?
                } else {
                    js.get(&owner, key.as_str().unwrap_or_default())?
                };
                if js.type_of(&field) == Type::String && matches!(key.as_str(), Some("text" | "data" | "arguments")) {
                    return Ok(json!(["string", ""]));
                }
                field
            }
            _ => {
                let id = sync_policy::decode(js, payload)?;
                claim(js, state, op, id)?;
                return Ok(Value::Null);
            }
        };
        describe(js, observed, &handles, &mut values)
    })?;
    Ok(())
}

pub(super) fn claim<J: Js>(js: J, state: &J::Value, kind: &str, id: J::Value) -> JsResult<J, ()> {
    let key = match kind {
        "message" => "messageIds",
        "tool call" => "toolCallIds",
        _ => "nativeToolIds",
    };
    let ids = js.get_static(state, key)?;
    let seen = js.truthy(&js.call_static(&ids, "has", std::slice::from_ref(&id))?);
    if let Some(prefix) = crate::history::admission::duplicate(kind, seen) {
        let message = js.call_static(&js.string(&prefix), "concat", &[id, js.string("'")])?;
        return Err(js.throw(js.new_instance("TypeError", &[message])?));
    }
    js.call_static(&ids, "add", &[id])?;
    Ok(())
}

fn handle_value<J: Js>(js: J, values: &[J::Value], handle: &Value) -> JsResult<J> {
    handle
        .as_u64()
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| values.get(index))
        .cloned()
        .ok_or_else(|| js.error("TypeError", "Invalid history content handle"))
}

fn describe<J: Js>(js: J, value: J::Value, handles: &J::Value, values: &mut Vec<J::Value>) -> JsResult<J, Value> {
    match js.type_of(&value) {
        Type::Null => return Ok(json!(["null"])),
        Type::Undefined => return Ok(json!(["undefined"])),
        Type::Boolean => return Ok(json!(["boolean", js.truthy(&value)])),
        Type::Number => return Ok(json!(["number", js.numeric(&value)])),
        Type::String => return Ok(json!(["string", sync_policy::encode(js, value)?])),
        _ => {}
    }
    let previous = js.call_static(handles, "get", std::slice::from_ref(&value))?;
    let handle = if js.is_undefined(&previous) {
        let next =
            u32::try_from(values.len()).map_err(|_| js.error("RangeError", "Too many history content values"))?;
        js.call_static(handles, "set", &[value.clone(), js.number(f64::from(next))])?;
        values.push(value.clone());
        json!(next)
    } else {
        sync_policy::encode(js, previous)?
    };
    if js.is_array(&value)? {
        Ok(json!([
            "array",
            handle,
            sync_policy::encode(js, js.get_static(&value, "length")?)?
        ]))
    } else if js.type_of(&value) == Type::Object {
        Ok(json!(["object", handle]))
    } else {
        Ok(json!(["opaque", handle]))
    }
}

pub(super) fn simple<J: Js>(js: J, value: &J::Value, multi: bool) -> JsResult<J, Option<[J::Value; 2]>> {
    SimpleMessage::new(js)?.inspect(value, multi)
}

pub(super) struct SimpleMessage<J: Js> {
    js: J,
    object: J::Value,
    prototype: J::Value,
    get_prototype: J::Value,
    has_own: J::Value,
}

impl<J: Js> SimpleMessage<J> {
    pub(super) fn new(js: J) -> JsResult<J, Self> {
        let object = js.global_value("Object")?;
        Ok(Self {
            js,
            prototype: js.get_static(&object, "prototype")?,
            get_prototype: js.get_static(&object, "getPrototypeOf")?,
            has_own: js.get_static(&object, "hasOwn")?,
            object,
        })
    }

    pub(super) fn inspect(&self, value: &J::Value, multi: bool) -> JsResult<J, Option<[J::Value; 2]>> {
        let js = self.js;
        if !self.plain(value)? {
            return Ok(None);
        }
        for key in ["id", "role", "content", "source"] {
            if !self.own(value, js.string(key))? {
                return Ok(None);
            }
        }
        let id = js.get_static(value, "id")?;
        let role = js.get_static(value, "role")?;
        let content = js.get_static(value, "content")?;
        let source = js.get_static(value, "source")?;
        if js.type_of(&id) != Type::String || js.type_of(&role) != Type::String || !js.is_array(&content)? {
            return Ok(None);
        }
        let length = js.numeric(&js.get_static(&content, "length")?).unwrap_or_default();
        if (!multi && length != 1.0) || (multi && length < 2.0) || !self.plain(&source)? {
            return Ok(None);
        }
        let mut index = 0_u32;
        while f64::from(index) < length {
            if !self.own(&content, js.number(f64::from(index)))?
                || !self.block(&js.get(&content, &index.to_string())?)?
            {
                return Ok(None);
            }
            index += 1;
        }
        if !self.own(&source, js.string("kind"))? || !js.equal(&js.get_static(&source, "kind")?, &js.string("user")) {
            return Ok(None);
        }
        Ok(Some([id, role]))
    }

    fn block(&self, block: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(self.plain(block)?
            && self.own(block, js.string("type"))?
            && self.own(block, js.string("text"))?
            && js.equal(&js.get_static(block, "type")?, &js.string("text"))
            && js.type_of(&js.get_static(block, "text")?) == Type::String
            && !js.has(block, "phase")?
            && !js.has(block, "annotations")?)
    }

    fn plain(&self, value: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        if js.type_of(value) != Type::Object {
            return Ok(false);
        }
        let proto = js.invoke(&self.get_prototype, &self.object, std::slice::from_ref(value))?;
        Ok(js.equal(&proto, &self.prototype))
    }

    fn own(&self, value: &J::Value, key: J::Value) -> JsResult<J, bool> {
        let js = self.js;
        Ok(js.truthy(&js.invoke(&self.has_own, &self.object, &[value.clone(), key])?))
    }
}
