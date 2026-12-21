use super::{Js, JsResult, overlay};
use crate::{
    agent_loop::validation::{dispatch, validate_header},
    io::bridge::policy::Fault,
    js_glue::Type,
};
use serde_json::{Value, json};

const KINDS: &[&str] = &[
    "unknown",
    "text-delta",
    "reasoning-delta",
    "block-start",
    "image-delta",
    "tool-call-delta",
    "block-end",
    "usage",
    "usage-progress",
    "finish",
];
const ERRORS: &[&str] = &[
    "",
    "chunk must be an object with a type",
    "chunk index must be a non-negative safe integer",
    "text delta must be a string",
    "text phase is invalid",
    "reasoning delta must be a string",
    "reasoning delta kind is invalid",
];

pub(super) fn create<J: Js>(js: J, limit: J::Value) -> JsResult<J> {
    let limit = js.numeric(&limit).unwrap_or(f64::INFINITY);
    js.function(move |[chunk, _, _]| {
        validate_chunk(js, chunk, limit)?;
        Ok(js.undefined())
    })
}

pub(super) fn validate_chunk<J: Js>(js: J, chunk: J::Value, limit: f64) -> JsResult<J, ()> {
    let code = validate_header(|fact| inspect(js, &chunk, fact))?;
    if code == 0.0 {
        return Ok(());
    }
    finish(js, chunk, code, limit)
}

fn inspect<J: Js>(js: J, chunk: &J::Value, fact: u32) -> JsResult<J, f64> {
    Ok(match fact {
        0 => flag(js.type_of(chunk) == Type::Object && js.type_of(&js.get_static(chunk, "type")?) == Type::String),
        1 => flag(js.has(chunk, "index")?),
        2 => js.numeric(&js.get_static(chunk, "index")?).unwrap_or(f64::NAN),
        3 => {
            let value = js.get_static(chunk, "index")?;
            let value = js.global_call("Number", &[value])?;
            flag(js.numeric(&value).is_some_and(|number| number < 0.0))
        }
        4 => {
            let value = js.get_static(chunk, "type")?;
            let Some(kind) = js.text(&value) else { return Ok(-7.0) };
            KINDS
                .iter()
                .position(|label| *label == kind)
                .filter(|index| *index > 0)
                .and_then(|index| u32::try_from(index).ok())
                .map_or(-7.0, f64::from)
        }
        5 => flag(js.type_of(&js.get_static(chunk, "text")?) == Type::String),
        6 => option(js, &js.get_static(chunk, "phase")?, &["commentary", "final-answer"]),
        _ => option(js, &js.get_static(chunk, "kind")?, &["summary", "content"]),
    })
}

fn flag(value: bool) -> f64 {
    f64::from(u8::from(value))
}

fn option<J: Js>(js: J, value: &J::Value, choices: &[&str]) -> f64 {
    flag(js.is_undefined(value) || js.text(value).is_some_and(|kind| choices.contains(&kind.as_str())))
}

fn finish<J: Js>(js: J, chunk: J::Value, code: f64, limit: f64) -> JsResult<J, ()> {
    if code == -7.0 {
        let value = js.global_call("String", &[js.get(&chunk, "type")?])?;
        let message = js.call(&js.string("unknown chunk type '"), "concat", &[value, js.string("'")])?;
        return Err(js.throw(js.new_instance("TypeError", &[message])?));
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded header code"
    )]
    let index = code.abs() as usize;
    if code < 0.0 {
        return Err(js.error("TypeError", ERRORS.get(index).copied().unwrap_or_default()));
    }
    let mut body = Body {
        js,
        chunk,
        values: Vec::new(),
    };
    let mut thrown = None;
    let result = dispatch(
        &json!({"kind": KINDS.get(index), "limit": limit}),
        &mut |kind, payload| {
            body.effect(kind, &payload).map_err(|error| {
                thrown = Some(error);
                Fault {
                    handle: Some(0),
                    ..Fault::new("Error", "Chunk read failed")
                }
            })
        },
    );
    match result {
        Ok(_) => Ok(()),
        Err(fault) => Err(thrown.unwrap_or_else(|| js.error(fault.name, &fault.message))),
    }
}

struct Body<J: Js> {
    js: J,
    chunk: J::Value,
    values: Vec<J::Value>,
}

impl<J: Js> Body<J> {
    fn describe(&mut self, value: J::Value, key: Option<&str>) -> JsResult<J, Value> {
        let js = self.js;
        let (tag, scalar) = match js.type_of(&value) {
            Type::Null => ("null", Value::Null),
            Type::Object if js.is_array(&value)? => ("array", Value::Null),
            Type::Object => ("object", Value::Null),
            Type::String if matches!(key, Some("text" | "data" | "arguments" | "argumentsDelta")) => {
                ("string", json!(""))
            }
            Type::String => ("string", json!(js.text(&value).unwrap_or_default())),
            Type::Number => ("number", json!(js.numeric(&value))),
            Type::Boolean => ("boolean", json!(js.truthy(&value))),
            Type::Undefined => ("undefined", Value::Null),
            Type::Function => ("function", Value::Null),
            Type::Other => ("other", Value::Null),
        };
        let handle = self.values.len();
        self.values.push(value);
        Ok(json!([tag, scalar, handle]))
    }

    fn value(&self, handle: Option<&Value>) -> J::Value {
        handle
            .and_then(Value::as_u64)
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.values.get(index).cloned())
            .unwrap_or_else(|| self.js.undefined())
    }

    fn effect(&mut self, kind: &str, payload: &Value) -> JsResult<J, Value> {
        let js = self.js;
        match kind {
            "root" => self.describe(self.chunk.clone(), None),
            "field" => {
                let key = payload.get(1).and_then(Value::as_str).unwrap_or_default();
                let value = js.get(&self.value(payload.get(0)), key)?;
                self.describe(value, Some(key))
            }
            "emptyField" => {
                let key = payload.get(1).and_then(Value::as_str).unwrap_or_default();
                let value = js.get(&self.value(payload.get(0)), key)?;
                Ok(json!(js.equal(&js.get(&value, "length")?, &js.number(0.0))))
            }
            "indexNegative" => Ok(json!(inspect(js, &self.value(Some(payload)), 3)? != 0.0)),
            "hasIndex" => Ok(json!(js.has(&self.value(Some(payload)), "index")?)),
            "typeString" => {
                let value = js.global_call("String", &[js.get(&self.value(Some(payload)), "type")?])?;
                Ok(json!(js.text(&value)))
            }
            "usageSnapshot" => {
                let usage = overlay(js, self.value(Some(payload)), &[("type", js.string("usage-progress"))])?;
                self.describe(usage, None)
            }
            "reverse" => {
                let reversed = js.call(&self.value(Some(payload)), "toReversed", &[])?;
                let describe = js
                    .elements(&reversed)?
                    .into_iter()
                    .map(|value| self.describe(value, None))
                    .collect::<JsResult<J, Vec<_>>>()?;
                Ok(json!(describe))
            }
            _ => Err(js.error("Error", "Unexpected stream validation effect")),
        }
    }
}
