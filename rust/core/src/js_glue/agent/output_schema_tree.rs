use std::fmt::Write as _;

use super::{Js, JsResult};
use crate::{
    js_glue::{Type, callback::bind_callback},
    tool_output::{
        schema::Verdict,
        schema_tree::{supports, validate},
    },
};

const VOCABULARY: &[&str] = &[
    "type",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "enum",
    "const",
    "minimum",
    "maximum",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "object",
    "array",
    "string",
    "number",
    "integer",
    "boolean",
    "null",
    "$schema",
    "$id",
    "title",
    "description",
    "default",
    "examples",
    "$comment",
    "deprecated",
    "readOnly",
    "writeOnly",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    Schema,
    Properties,
    Data,
    Plain,
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("capture") => {
            js.call(&collection(js, hooks, "captured", "WeakSet")?, "add", &[input])?;
            Ok(js.undefined())
        }
        Some("check") => Ok(js.string(check(js, input, js.get(args, "2")?, hooks)?)),
        Some("supported") => {
            let packed = pack_schema(js, input, hooks)?;
            Ok(js.boolean(js.truthy(&js.opt_get_static(&packed, "supported")?)))
        }
        _ => Err(js.error("TypeError", "Unknown output schema tree operation")),
    }
}

/// The verdict for one value: `valid`, `invalid` or `unsupported`.
fn check<J: Js>(js: J, schema: J::Value, value: J::Value, hooks: &J::Value) -> JsResult<J, &'static str> {
    let packed = pack_schema(js, schema, hooks)?;
    if js.is_undefined(&packed) {
        return Ok("unsupported");
    }
    match js.text(&js.get_static(&packed, "terminal")?).as_deref() {
        Some("valid") => return Ok("valid"),
        Some("invalid") => return Ok("invalid"),
        Some(_) => return Ok("unsupported"),
        None => {}
    }
    let strings = js.new_instance("Map", &[js.get_static(&packed, "strings")?])?;
    let equality = js.truthy(&js.get_static(&packed, "hostEquality")?);
    let mut data = Packed::new(js, strings, equality);
    if !data.append(value, 0, Position::Data)? {
        return Ok("unsupported");
    }
    let words = js.text(&js.get_static(&packed, "words")?).unwrap_or_default();
    Ok(match validate(&decode_words(&words), &data.words) {
        Verdict::Valid => "valid",
        Verdict::Invalid => "invalid",
        Verdict::Unsupported => "unsupported",
    })
}

/// A packed schema is cached on the JavaScript side, one 16-digit group per word.
fn encode_words(words: &[f64]) -> String {
    let mut text = String::with_capacity(words.len() * 16);
    for word in words {
        let _ = write!(text, "{:016x}", word.to_bits());
    }
    text
}

fn decode_words(text: &str) -> Vec<f64> {
    text.as_bytes()
        .chunks(16)
        .filter_map(|group| std::str::from_utf8(group).ok())
        .filter_map(|group| u64::from_str_radix(group, 16).ok())
        .map(f64::from_bits)
        .collect()
}

/// `JSON.stringify` with sorted object keys, through the live array and object methods.
fn canonical_json<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let value = canonical(js, value)?;
    js.call_static(&js.global_value("JSON")?, "stringify", &[value])
}

fn canonical<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_array(&value)? {
        let nested = js.function(move |[item, _, _]| canonical(js, item))?;
        return js.call_static(&value, "map", &[nested]);
    }
    if js.type_of(&value) != Type::Object {
        return Ok(value);
    }
    let object = js.global_value("Object")?;
    let keys = js.call_static(&object, "keys", std::slice::from_ref(&value))?;
    let keys = js.call_static(&keys, "sort", &[])?;
    let entry = bind_callback(js, &value, move |[value, key, _]| {
        let item = js.call_static(&js.global_value("Reflect")?, "get", &[value, key.clone()])?;
        js.array(&[key, canonical(js, item)?])
    })?;
    let entries = js.call_static(&keys, "map", &[entry])?;
    js.call_static(&object, "fromEntries", &[entries])
}

fn collection<J: Js>(js: J, hooks: &J::Value, name: &str, kind: &'static str) -> JsResult<J> {
    let map = js.get(hooks, name)?;
    if !js.is_undefined(&map) {
        return Ok(map);
    }
    let map = js.new_instance(kind, &[])?;
    js.set(hooks, name, &map)?;
    Ok(map)
}

fn pack_schema<J: Js>(js: J, schema: J::Value, hooks: &J::Value) -> JsResult<J> {
    let has_key = js.type_of(&schema) == Type::Object && !js.is_array(&schema)?;
    let equality = host_equality(js, hooks)?;
    let schemas = collection(js, hooks, "schemas", "WeakMap")?;
    if has_key && !equality {
        let cached = js.call(&schemas, "get", std::slice::from_ref(&schema))?;
        if js.truthy(&cached) {
            return Ok(cached);
        }
    }
    let strings = js.new_instance("Map", &[])?;
    for (index, name) in (1_u32..).zip(VOCABULARY) {
        js.call(&strings, "set", &[js.string(name), js.number(f64::from(index))])?;
    }
    let mut tree = Packed::new(js, strings.clone(), equality);
    if !tree.append(schema.clone(), 0, Position::Schema)? {
        return Ok(js.undefined());
    }
    // Decide on the existing capture. A terminal schema must never inspect
    // the instance, including its accessors or proxy traps.
    let supported = supports(&tree.words);
    let terminal = if !supported {
        js.string("unsupported")
    } else if js.type_of(&schema) == Type::Boolean {
        js.string(if js.truthy(&schema) { "valid" } else { "invalid" })
    } else {
        js.undefined()
    };
    let encoded = js.record(&[
        ("words", js.string(&encode_words(&tree.words))),
        ("supported", js.boolean(supported)),
        ("terminal", terminal),
        ("strings", strings),
        ("hostEquality", js.boolean(tree.uses_equality)),
    ])?;
    if has_key && !equality {
        let captured = collection(js, hooks, "captured", "WeakSet")?;
        if js.truthy(&js.call(&captured, "has", std::slice::from_ref(&schema))?) {
            js.call(&schemas, "set", &[schema, encoded.clone()])?;
        }
    }
    Ok(encoded)
}

fn host_equality<J: Js>(js: J, hooks: &J::Value) -> JsResult<J, bool> {
    let object = js.global_value("Object")?;
    let array = js.global_value("Array")?;
    let prototype = js.get(&array, "prototype")?;
    if !js.equal(
        &js.get(&js.global_value("JSON")?, "stringify")?,
        &js.get(hooks, "stringify")?,
    ) || js.truthy(&js.call(&object, "hasOwn", &[js.get(&object, "prototype")?, js.string("toJSON")])?)
        || js.truthy(&js.call(&object, "hasOwn", &[prototype.clone(), js.string("toJSON")])?)
        || !js.equal(&js.get(&prototype, "map")?, &js.get(hooks, "arrayMap")?)
        || !js.equal(&js.get(&prototype, "sort")?, &js.get(hooks, "arraySort")?)
    {
        return Ok(true);
    }
    let species = js.get(&js.global_value("Symbol")?, "species")?;
    let descriptor = js.call(&object, "getOwnPropertyDescriptor", &[array, species])?;
    Ok(!js.equal(&js.opt_get(&descriptor, "get")?, &js.get(hooks, "arraySpecies")?))
}

struct Packed<J: Js> {
    js: J,
    strings: J::Value,
    words: Vec<f64>,
    nodes: u32,
    host_equality: bool,
    uses_equality: bool,
}

impl<J: Js> Packed<J> {
    fn new(js: J, strings: J::Value, host_equality: bool) -> Self {
        Self {
            js,
            strings,
            words: Vec::new(),
            nodes: 0,
            host_equality,
            uses_equality: false,
        }
    }

    fn token(&self, value: J::Value) -> JsResult<J, f64> {
        let js = self.js;
        let known = js.call(&self.strings, "get", std::slice::from_ref(&value))?;
        if let Some(known) = js.numeric(&known) {
            return Ok(known);
        }
        let next = self.number(&js.get(&self.strings, "size")?) + 1.0;
        js.call(&self.strings, "set", &[value, js.number(next)])?;
        Ok(next)
    }

    fn number(&self, value: &J::Value) -> f64 {
        self.js.numeric(value).unwrap_or(f64::NAN)
    }

    fn literal(&mut self, value: J::Value, tag: f64) -> JsResult<J, ()> {
        let canonical = canonical_json(self.js, value)?;
        let word = self.token(canonical)?;
        self.words.extend([tag, word]);
        Ok(())
    }

    fn append(&mut self, value: J::Value, depth: u32, position: Position) -> JsResult<J, bool> {
        self.nodes += 1;
        if self.nodes > 131_072 || depth > 64 {
            return Ok(false);
        }
        let js = self.js;
        if self.host_equality && position == Position::Data {
            self.literal(value.clone(), 8.0)?;
        }
        match js.type_of(&value) {
            Type::Null => self.words.push(0.0),
            Type::Boolean => self.words.push(if js.truthy(&value) { 2.0 } else { 1.0 }),
            Type::Number => {
                let number = self.number(&value);
                if !number.is_finite() {
                    return Ok(false);
                }
                self.words.extend([3.0, number]);
            }
            Type::String => {
                let points = js.call(&js.global_value("Array")?, "from", std::slice::from_ref(&value))?;
                let length = self.number(&js.get(&points, "length")?);
                let token = self.token(value)?;
                self.words.extend([4.0, token, length]);
            }
            Type::Object if js.is_array(&value)? => return self.list(&value, depth, position),
            Type::Object => return self.object(&value, depth, position),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn list(&mut self, value: &J::Value, depth: u32, position: Position) -> JsResult<J, bool> {
        let js = self.js;
        let length = js.get(value, "length")?;
        self.words.extend([5.0, self.number(&length)]);
        let nested = if position == Position::Data {
            Position::Data
        } else {
            Position::Plain
        };
        let mut index = 0_u32;
        while f64::from(index) < self.number(&length) {
            let key = index.to_string();
            index += 1;
            if js.has(value, &key)? && !self.append(js.get(value, &key)?, depth + 1, nested)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn object(&mut self, value: &J::Value, depth: u32, position: Position) -> JsResult<J, bool> {
        let js = self.js;
        let fields = js.call(&js.global_value("Object")?, "entries", std::slice::from_ref(value))?;
        self.words.extend([6.0, self.number(&js.get(&fields, "length")?)]);
        for pair in js.elements(&fields)? {
            let key = js.get(&pair, "0")?;
            let token = self.token(key.clone())?;
            self.words.push(token);
            if position == Position::Schema && token > 13.0 {
                self.words.push(0.0);
            } else if !self.field(js.text(&key).as_deref(), js.get(&pair, "1")?, (depth + 1, position))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn field(&mut self, key: Option<&str>, value: J::Value, (depth, position): (u32, Position)) -> JsResult<J, bool> {
        let nested = match (position, key) {
            (Position::Properties, _) => Position::Schema,
            (Position::Schema, Some("properties")) => Position::Properties,
            (Position::Schema, Some("items" | "additionalProperties")) => Position::Schema,
            (Position::Schema, Some("const")) if self.host_equality => {
                self.uses_equality = true;
                self.literal(value, 7.0)?;
                return Ok(true);
            }
            (Position::Schema, Some("enum")) if self.host_equality && self.js.is_array(&value)? => {
                return self.enumeration(&value);
            }
            (Position::Schema, _) => Position::Plain,
            _ => position,
        };
        self.append(value, depth, nested)
    }

    fn enumeration(&mut self, value: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let length = js.get(value, "length")?;
        self.words.extend([5.0, self.number(&length)]);
        let mut index = 0_u32;
        while f64::from(index) < self.number(&length) {
            let key = index.to_string();
            index += 1;
            if js.has(value, &key)? {
                self.uses_equality = true;
                self.literal(js.get(value, &key)?, 7.0)?;
            }
        }
        Ok(true)
    }
}
