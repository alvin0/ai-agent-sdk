use super::{Js, JsResult};
use crate::{
    js_glue::{
        Type,
        callback::bind_callback,
        number_or,
        promise::{Scope, promise},
    },
    run_engine::agent::ToolBudget,
    tool_output::spill::read as reader,
};

pub(super) fn create<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let store = js.get(args, "0")?;
    let limit = number_or(js, js.get(args, "1")?, f64::from(reader::PAGE_SIZE));
    let state = js.record(&[("store", store), ("limit", limit.clone())])?;
    let execute = bind_callback(js, &state, move |[state, input, _]| {
        promise(js, move |scope| read(js, scope, state, input))
    })?;
    let parse = js.function(move |[input, _, _]| parse(js, &input))?;
    let parallel =
        js.function(move |_| Ok(js.boolean(matches!(reader::MODE, crate::run_engine::ToolMode::Parallel))))?;
    let default = js.global_call("String", &[limit])?;
    let schema = reader::parameters(&js.text(&default).unwrap_or_default());
    let tool = js.record(&[
        ("name", js.get(hooks, "SPILL_TOOL_NAME")?),
        ("description", js.string(reader::DESCRIPTION)),
        ("parameters", js.parse(js.string(&schema.to_string()))?),
        ("budgetExempt", js.boolean(ToolBudget::reader().exempt)),
        ("parse", parse),
        ("isConcurrencySafe", parallel),
        ("execute", execute),
    ])?;
    js.call(hooks, "defineTool", &[tool])
}

fn parse<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let invalid = |message: String| js.error("TypeError", &message);
    reader::object(js.type_of(input) == Type::Object).map_err(invalid)?;
    let locator = js.get(input, "locator")?;
    reader::locator(js.type_of(&locator) == Type::String && js.truthy(&locator)).map_err(invalid)?;
    let parsed = js.record(&[("locator", locator)])?;
    for key in ["offset", "limit"] {
        let value = js.get(input, key)?;
        if !js.is_undefined(&value) {
            let count = reader::number(key, js.numeric(&value)).map_err(invalid)?;
            js.define(&parsed, key, &js.number(count))?;
        }
    }
    let pattern = js.get(input, "pattern")?;
    if !js.is_undefined(&pattern) {
        let text = (js.type_of(&pattern) == Type::String).then(|| js.truthy(&pattern));
        if reader::pattern(text).map_err(invalid)? {
            js.define(&parsed, "pattern", &pattern)?;
        }
    }
    js.call(&js.global_value("Object")?, "freeze", &[parsed])
}
async fn read<J: Js>(js: J, scope: Scope<J>, state: J::Value, input: J::Value) -> JsResult<J> {
    let store = js.get(&state, "store")?;
    let locator = js.get(&input, "locator")?;
    if let Some(limit) = reader::search_limit(!js.is_undefined(&js.get(&input, "pattern")?)) {
        let pending = js.call(
            &store,
            "search",
            &[locator, js.get(&input, "pattern")?, js.number(f64::from(limit))],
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
    let total = js.get(slice, "totalChars")?;
    let next =
        reader::next(number(&offset), number(&length), number(&total)).map_or_else(|| js.null(), |end| js.number(end));
    js.record(&[
        ("locator", js.get(input, "locator")?),
        ("offset", js.get(slice, "offset")?),
        ("nextOffset", next),
        ("totalChars", js.get(slice, "totalChars")?),
        ("text", js.get(slice, "text")?),
    ])
}

fn unknown<J: Js>(js: J, locator: J::Value) -> JsResult<J> {
    js.record(&[("locator", locator), ("error", js.string(reader::EXPIRED))])
}
