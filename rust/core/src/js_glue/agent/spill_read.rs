use super::{Js, JsResult};
use crate::js_glue::{
    Type,
    callback::bind_callback,
    number_or,
    promise::{Scope, promise},
};
use serde_json::json;

pub(super) fn create<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let store = js.get(args, "0")?;
    let limit = number_or(js, js.get(args, "1")?, 8_000.0);
    let state = js.record(&[("store", store), ("limit", limit.clone())])?;
    let execute = bind_callback(js, &state, move |[state, input, _]| {
        promise(js, move |scope| read(js, scope, state, input))
    })?;
    let parse = js.function(move |[input, _, _]| parse(js, &input))?;
    let parallel = js.function(move |_| Ok(js.boolean(true)))?;
    let default = js.global_call("String", &[limit])?;
    let schema = schema(js, &js.text(&default).unwrap_or_default())?;
    let tool = js.record(&[
        ("name", js.get(hooks, "SPILL_TOOL_NAME")?),
        (
            "description",
            js.string(concat!(
                "Read or search the full output of an earlier tool call that was too large to",
                " show in full. Pass the locator from that result. Use pattern to find matching lines,",
                " or offset/limit to page through it."
            )),
        ),
        ("parameters", schema),
        ("budgetExempt", js.boolean(true)),
        ("parse", parse),
        ("isConcurrencySafe", parallel),
        ("execute", execute),
    ])?;
    js.call(hooks, "defineTool", &[tool])
}

fn schema<J: Js>(js: J, default_limit: &str) -> JsResult<J> {
    let schema = json!({
        "type": "object",
        "properties": {
            "locator": {"type": "string", "description": "The locator printed with the shortened result."},
            "offset": {"type": "number", "description": "Character offset to start reading from."},
            "limit": {"type": "number", "description": format!("Characters to read; defaults to {default_limit}.")},
            "pattern": {
                "type": "string",
                "description": "Regular expression matched per line; returns matching lines with numbers."
            }
        },
        "required": ["locator"],
        "additionalProperties": false
    });
    js.parse(js.string(&schema.to_string()))
}

fn parse<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    if js.type_of(input) != Type::Object {
        return Err(js.error("TypeError", "arguments must be an object"));
    }
    let locator = js.get(input, "locator")?;
    if js.type_of(&locator) != Type::String || !js.truthy(&locator) {
        return Err(js.error("TypeError", "locator must be a non-empty string"));
    }
    let parsed = js.record(&[("locator", locator)])?;
    for key in ["offset", "limit"] {
        let value = js.get(input, key)?;
        if js.is_undefined(&value) {
            continue;
        }
        let count = js
            .numeric(&value)
            .filter(|count| count.is_finite() && *count >= 0.0)
            .ok_or_else(|| js.error("TypeError", &format!("{key} must be a non-negative number")))?;
        js.define(&parsed, key, &js.number(count.floor()))?;
    }
    let pattern = js.get(input, "pattern")?;
    if !js.is_undefined(&pattern) {
        if js.type_of(&pattern) != Type::String {
            return Err(js.error("TypeError", "pattern must be a string"));
        }
        if js.truthy(&pattern) {
            js.define(&parsed, "pattern", &pattern)?;
        }
    }
    js.call(&js.global_value("Object")?, "freeze", &[parsed])
}

async fn read<J: Js>(js: J, scope: Scope<J>, state: J::Value, input: J::Value) -> JsResult<J> {
    let store = js.get(&state, "store")?;
    let locator = js.get(&input, "locator")?;
    if !js.is_undefined(&js.get(&input, "pattern")?) {
        let pending = js.call(
            &store,
            "search",
            &[locator, js.get(&input, "pattern")?, js.number(200.0)],
        );
        let result = scope.wait_result(pending).await?;
        let locator = js.get(&input, "locator")?;
        return if js.is_undefined(&result) {
            unknown(js, locator)
        } else {
            let matches = js.call(&js.global_value("Array")?, "from", &[result])?;
            js.record(&[("locator", locator), ("matches", matches)])
        };
    }
    let offset = js.get(&input, "offset")?;
    let limit = js.get(&input, "limit")?;
    let range = js.record(&[
        ("offset", if js.nullish(&offset) { js.number(0.0) } else { offset }),
        (
            "limit",
            if js.nullish(&limit) {
                js.get(&state, "limit")?
            } else {
                limit
            },
        ),
    ])?;
    let slice = scope.wait_result(js.call(&store, "read", &[locator, range])).await?;
    if js.is_undefined(&slice) {
        return unknown(js, js.get(&input, "locator")?);
    }
    page(js, &input, &slice)
}

fn page<J: Js>(js: J, input: &J::Value, slice: &J::Value) -> JsResult<J> {
    let offset = js.get(slice, "offset")?;
    let text = js.get(slice, "text")?;
    let points = js.call(&js.global_value("Array")?, "from", &[text])?;
    let number = |value| js.numeric(value).unwrap_or(f64::NAN);
    let length = js.get(&points, "length")?;
    let end = number(&offset) + number(&length);
    let total = js.get(slice, "totalChars")?;
    let next = if end < number(&total) {
        js.number(end)
    } else {
        js.null()
    };
    js.record(&[
        ("locator", js.get(input, "locator")?),
        ("offset", js.get(slice, "offset")?),
        ("nextOffset", next),
        ("totalChars", js.get(slice, "totalChars")?),
        ("text", js.get(slice, "text")?),
    ])
}

fn unknown<J: Js>(js: J, locator: J::Value) -> JsResult<J> {
    js.record(&[
        ("locator", locator),
        (
            "error",
            js.string(concat!(
                "Saved output is unavailable; the locator may have expired. This does not mean",
                " the original operation failed. Check an existing receipt or current state.",
                " Repeat the operation only when the host confirms it is safe."
            )),
        ),
    ])
}
