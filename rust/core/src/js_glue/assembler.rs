use super::{
    Js, JsResult, Type,
    callback::bind_callback,
    sync_policy::{decode, encode, run_effects},
};
use crate::{js_json_utf16, leaf::assembly::Assembly};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    slice::from_ref,
};

struct Assembler<T> {
    core: Assembly,
    indexes: RefCell<HashMap<u64, u32>>,
    next_index: Cell<u32>,
    text: RefCell<Option<(T, Vec<u16>)>>,
}

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.record(&[
        ("values", js.array(&[])?),
        ("indexes", js.array(&[])?),
        ("indexMap", js.new_instance("Map", &[])?),
        ("createMessage", js.get(args, "0")?),
    ])?;
    let assembler = Assembler {
        core: Assembly::default(),
        indexes: RefCell::default(),
        next_index: Cell::default(),
        text: RefCell::default(),
    };
    bind_callback(js, &state, move |[state, operation, input]| {
        let name = js.text(&operation).unwrap_or_default();
        assembler.apply((js, &state), &name, input)
    })
}

impl<T: Clone> Assembler<T> {
    fn apply<J: Js<Value = T>>(&self, (js, state): (J, &T), operation: &str, input: T) -> JsResult<J> {
        let host = Host {
            js,
            assembler: self,
            state,
            input,
            chunk_type: if operation == "push" { js.undefined() } else { js.null() },
        };
        let mut host = host;
        if operation == "push" {
            host.chunk_type = js.get_static(&host.input, "type")?;
            if js.equal(&host.chunk_type, &js.string("text-delta")) {
                let index = host.index(js.get_static(&host.input, "index")?)?;
                self.core.push_text_delta(index, |phase| host.read_text(phase))?;
                return Ok(js.undefined());
            }
        }
        let apply = if operation == "message" { "blocks" } else { operation };
        let result = run_effects(
            js,
            |effect| self.core.dispatch(apply, effect),
            |kind, value| host.effect(kind, &value),
        )?;
        host.project(operation, result)
    }
}

struct Host<'a, J: Js> {
    js: J,
    assembler: &'a Assembler<J::Value>,
    state: &'a J::Value,
    input: J::Value,
    chunk_type: J::Value,
}

impl<J: Js> Host<'_, J> {
    fn index(&self, value: J::Value) -> JsResult<J, u32> {
        let js = self.js;
        let value = if js.numeric(&value) == Some(0.0) {
            js.number(0.0)
        } else {
            value
        };
        if let Some(number) = js.numeric(&value) {
            let bits = if number.is_nan() {
                f64::NAN.to_bits()
            } else {
                number.to_bits()
            };
            let previous = self.assembler.indexes.borrow().get(&bits).copied();
            if let Some(index) = previous {
                return Ok(index);
            }
            let index = self.store_index(value)?;
            self.assembler.indexes.borrow_mut().insert(bits, index);
            return Ok(index);
        }
        let map = js.get_static(self.state, "indexMap")?;
        if let Some(previous) = js.numeric(&js.call_static(&map, "get", from_ref(&value))?) {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "Stored u32 index"
            )]
            return Ok(previous as u32);
        }
        let index = self.store_index(value.clone())?;
        js.call_static(&map, "set", &[value, js.number(f64::from(index))])?;
        Ok(index)
    }

    fn store_index(&self, value: J::Value) -> JsResult<J, u32> {
        let js = self.js;
        let index = self.assembler.next_index.get();
        let next = index
            .checked_add(1)
            .ok_or_else(|| js.error("RangeError", "Block assembler index limit exceeded"))?;
        js.set(&js.get_static(self.state, "indexes")?, &index.to_string(), &value)?;
        self.assembler.next_index.set(next);
        Ok(index)
    }

    fn put(&self, value: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let values = js.get_static(self.state, "values")?;
        let id = js.numeric(&js.get_static(&values, "length")?).unwrap_or_default();
        js.call_static(&values, "push", &[value])?;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "JavaScript array length"
        )]
        let id = id as u64;
        Ok(json!(id))
    }

    fn get(&self, field: &'static str, index: &Value) -> JsResult<J> {
        self.js.get(&self.js.get_static(self.state, field)?, &index.to_string())
    }

    fn read_text(&self, phase: bool) -> JsResult<J, Option<Vec<u16>>> {
        let js = self.js;
        if phase {
            let initial = js.get_static(&self.input, "phase")?;
            if js.nullish(&initial) || js.type_of(&initial) != Type::String && encode_value(js, initial)?.is_null() {
                return Ok(None);
            }
            let value = js.get_static(&self.input, "phase")?;
            let raw = js.stringify(js.record(&[("value", value)])?)?;
            return Ok(Some(js.text(&raw).unwrap_or_default().encode_utf16().collect()));
        }
        let text = js.get_static(&self.input, "text")?;
        {
            let previous = self.assembler.text.borrow();
            if let Some((_, units)) = previous.as_ref().filter(|(value, _)| js.equal(value, &text)) {
                return Ok(Some(units.clone()));
            }
        }
        let encoded = encode_value(js, text.clone())?;
        let units = js_json_utf16::units(encoded.as_str().unwrap_or_default());
        if js.type_of(&text) == Type::String && units.len() <= 64 {
            self.assembler.text.replace(Some((text, units.clone())));
        }
        Ok(Some(units))
    }

    fn effect(&self, kind: &str, value: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let data = match kind {
            "chunk" => return self.chunk(value.as_str().unwrap_or_default()),
            "describeChunk" => {
                let raw = js.call_static(&js.global_value("JSON")?, "stringify", from_ref(&self.input))?;
                if js.is_undefined(&raw) {
                    js.global_call("String", from_ref(&self.input))?
                } else {
                    raw
                }
            }
            "indexString" => js.global_call("String", &[self.get("indexes", value)?])?,
            "blockTag" => js.opt_get_static(&self.block(value)?, "type")?,
            "blockText" => js.get_static(&self.block(value)?, "text")?,
            "finishTag" => js.opt_get_static(&self.get("values", value)?, "kind")?,
            "replayLength" => {
                js.opt_get_static(&js.opt_get_static(&self.get("values", value)?, "blocks")?, "length")?
            }
            _ => return Err(js.error("Error", "Unknown Core assembly effect")),
        };
        encode_value(js, data)
    }

    fn chunk(&self, field: &str) -> JsResult<J, Value> {
        let js = self.js;
        match field {
            "type" => encode_value(js, self.chunk_type.clone()),
            "index" => Ok(json!(self.index(js.get_static(&self.input, "index")?)?)),
            "blockTypeFromPayload" => encode_value(js, js.get_static(&js.get_static(&self.input, "block")?, "type")?),
            "nameLength" => encode_value(js, js.get_static(&js.get_static(&self.input, "name")?, "length")?),
            _ => {
                let data = js.get(&self.input, field)?;
                if matches!(field, "block" | "usage" | "reason" | "replayState") && !js.is_undefined(&data) {
                    self.put(data)
                } else {
                    encode_value(js, data)
                }
            }
        }
    }

    fn block(&self, row: &Value) -> JsResult<J> {
        if let Some(index) = row.get("ref") {
            return self.get("values", index);
        }
        decode(self.js, row.get("block").cloned().unwrap_or_default())
    }

    fn project(&self, operation: &str, value: Value) -> JsResult<J> {
        let js = self.js;
        match operation {
            "push" => Ok(js.undefined()),
            "blocks" | "interruptedBlocks" | "message" => {
                let rows = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|row| self.block(row))
                    .collect::<JsResult<J, Vec<_>>>()?;
                let content = js.array(&rows)?;
                if operation != "message" {
                    return Ok(content);
                }
                let seed = js.record(&[
                    ("role", js.string("assistant")),
                    ("content", content),
                    ("source", self.input.clone()),
                ])?;
                js.invoke(&js.get_static(self.state, "createMessage")?, &js.undefined(), &[seed])
            }
            "textBlocks" => {
                let rows = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|row| {
                        js.record(&[
                            ("index", self.get("indexes", row.get("index").unwrap_or(&Value::Null))?),
                            ("block", self.block(row.get("block").unwrap_or(&Value::Null))?),
                            (
                                "beforeNativeCall",
                                js.boolean(row.get("beforeNativeCall").and_then(Value::as_bool).unwrap_or_default()),
                            ),
                        ])
                    })
                    .collect::<JsResult<J, Vec<_>>>()?;
                js.array(&rows)
            }
            "replay" => self.replay(&value),
            "usage" | "finish" => {
                let stored = if value.is_null() {
                    js.undefined()
                } else {
                    self.get("values", &value)?
                };
                if operation == "finish" && js.nullish(&stored) {
                    js.record(&[("kind", js.string("stop"))])
                } else {
                    Ok(stored)
                }
            }
            _ => decode(js, value),
        }
    }

    fn replay(&self, value: &Value) -> JsResult<J> {
        let js = self.js;
        let Some(reference) = value.get("ref").filter(|value| !value.is_null()) else {
            return Ok(js.undefined());
        };
        let envelope = self.get("values", reference)?;
        let Some(kept) = value.get("kept") else {
            return Ok(envelope);
        };
        let response = js.get_static(&envelope, "response")?;
        let blocks = js.get_static(&envelope, "blocks")?;
        let kept = decode(js, kept.clone())?;
        let keep = bind_callback(js, &kept, move |[kept, _, position]| {
            js.call_static(&kept, "includes", &[position])
        })?;
        let blocks = js.call_static(&blocks, "filter", &[keep])?;
        js.record(&[("response", response), ("blocks", blocks)])
    }
}

fn encode_value<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    if matches!(
        js.type_of(&value),
        Type::Undefined | Type::Null | Type::Boolean | Type::String | Type::Number
    ) {
        return super::leaf_effect::encode(js, value);
    }
    let mut record = encode(js, js.record(&[("value", value)])?)?;
    Ok(record.get_mut("value").map(Value::take).unwrap_or_default())
}
