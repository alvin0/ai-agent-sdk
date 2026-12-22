use super::{Js, JsResult, Type, bind_callback};
use serde_json::json;

pub(super) fn tool<J: Js>(js: J, hooks: &J::Value, dependencies: J::Value, bytes: J::Value) -> JsResult<J> {
    let map = js.new_instance("Map", &[])?;
    for worker in js.elements(&dependencies)? {
        let name = js.get(&js.get(&worker, "request")?, "name")?;
        js.call(&map, "set", &[name, js.get(&worker, "evidence")?])?;
    }
    let data = js.record(&[("map", map), ("bytes", bytes), ("hooks", hooks.clone())])?;
    let schema = json!({"type":"object","properties":{"name":{"type":"string"},"offset":{"type":"integer","minimum":0}},
        "required":["name"],"additionalProperties":false});
    let fields = js.record(&[
        ("name", js.string("read_dependency_result")),
        (
            "description",
            js.string(concat!(
                "Read a bounded page from an original dependency result, including after closure. ",
                "Full handoffs already contain the same result. Use nextOffset until null; ",
                "partial/failed results are not completed work.",
            )),
        ),
        ("parameters", js.parse(js.string(&schema.to_string()))?),
        ("parse", js.function(move |[raw, _, _]| parse(js, &raw))?),
        (
            "execute",
            bind_callback(js, &data, move |[data, args, _]| page(js, &data, &args))?,
        ),
        ("isConcurrencySafe", js.function(move |_| Ok(js.boolean(true)))?),
    ])?;
    js.call(hooks, "markControl", &[js.call(hooks, "defineTool", &[fields])?])
}

fn parse<J: Js>(js: J, raw: &J::Value) -> JsResult<J> {
    if js.type_of(raw) != Type::Object {
        return Err(js.error("TypeError", "dependency name and offset required"));
    }
    let name = js.get(raw, "name")?;
    let offset = js.get(raw, "offset")?;
    let offset = if js.nullish(&offset) { js.number(0.0) } else { offset };
    if js.type_of(&name) != Type::String
        || js
            .numeric(&offset)
            .is_none_or(|n| !(0.0..=9_007_199_254_740_991.0).contains(&n) || n.fract() != 0.0)
    {
        return Err(js.error("TypeError", "invalid dependency name or offset"));
    }
    js.record(&[("name", name), ("offset", offset)])
}

fn page<J: Js>(js: J, data: &J::Value, args: &J::Value) -> JsResult<J> {
    let hooks = js.get(data, "hooks")?;
    let name = js.get(args, "name")?;
    let offset = js.get(args, "offset")?;
    let producer = js.call(&js.get(data, "map")?, "get", std::slice::from_ref(&name))?;
    if js.is_undefined(&producer) {
        return Err(js.error("Error", "this worker was not commissioned against that dependency"));
    }
    let text = js.opt_get(&js.get(&producer, "result")?, "text")?;
    let text = if js.nullish(&text) { js.string("") } else { text };
    js.call(&hooks, "assertDependencyOffset", &[text.clone(), offset.clone()])?;
    let page = js.call(
        &hooks,
        "prefixWithinBytes",
        &[
            js.call(&text, "slice", std::slice::from_ref(&offset))?,
            js.get(data, "bytes")?,
        ],
    )?;
    let next = js.numeric(&offset).unwrap_or_default() + js.numeric(&js.get(&page, "length")?).unwrap_or_default();
    let status = js.get(&producer, "status")?;
    let succeeded = js.opt_get(&js.get(&producer, "result")?, "succeeded")?;
    let succeeded = if js.nullish(&succeeded) {
        js.boolean(false)
    } else {
        succeeded
    };
    let result = js.record(&[("name", name), ("status", status), ("succeeded", succeeded)])?;
    if !js.is_undefined(&js.get(&producer, "error")?) {
        js.define(&result, "error", &js.get(&producer, "error")?)?;
    }
    js.define(&result, "text", &page)?;
    let next = if next < js.numeric(&js.get(&text, "length")?).unwrap_or_default() {
        js.number(next)
    } else {
        js.null()
    };
    js.define(&result, "nextOffset", &next)?;
    Ok(result)
}
