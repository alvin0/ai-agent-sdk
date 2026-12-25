mod worker;

use super::{Js, JsResult, is_catalog};
use crate::js_glue::{Type, callback::bind_callback};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let op = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    match op.as_str() {
        "depth" => depth(js, &first),
        "select" => {
            let facts = depth(js, &js.get(&args, "2")?)?;
            js.set(&facts, "child", &js.get(&args, "3")?)?;
            let effect = bind_callback(js, &first, move |[tools, _, _]| names(js, &tools))?;
            let indices = policy(js, &hooks, "cap.filter", [facts, effect])?;
            select(js, first, indices)
        }
        "list" => list(js, &hooks, first),
        "code" => code(js, &hooks, &first),
        "worker" => worker::tools(
            js,
            &hooks,
            [first, js.get(&args, "2")?, js.get(&args, "3")?, js.get(&args, "4")?],
        ),
        _ => Err(js.error("TypeError", "Unknown team capability command")),
    }
}

fn policy<J: Js>(js: J, hooks: &J::Value, op: &str, [facts, effect]: [J::Value; 2]) -> JsResult<J> {
    js.call(hooks, "policy", &[js.string(op), facts, effect])
}

fn depth<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let facts = js.object()?;
    for key in ["depth", "maxDepth"] {
        let value = js.get(options, key)?;
        let value = match js.type_of(&value) {
            Type::Null | Type::Undefined => js.undefined(),
            Type::Number => value,
            _ => js.null(),
        };
        js.set(&facts, key, &value)?;
    }
    Ok(facts)
}

fn names<J: Js>(js: J, tools: &J::Value) -> JsResult<J> {
    js.call(tools, "map", &[js.function(move |[tool, _, _]| js.get(&tool, "name"))?])
}

fn select<J: Js>(js: J, tools: J::Value, indices: J::Value) -> JsResult<J> {
    if js.nullish(&indices) {
        return Ok(tools);
    }
    let map = bind_callback(js, &tools, move |[tools, index, _]| indexed(js, &tools, index))?;
    js.call(&indices, "map", &[map])
}

fn indexed<J: Js>(js: J, list: &J::Value, index: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Reflect")?, "get", &[list.clone(), index])
}

fn iterable<J: Js>(js: J, value: J::Value) -> JsResult<J, Vec<J::Value>> {
    js.elements(&js.call(&js.global_value("Array")?, "from", &[value])?)
}

fn list<J: Js>(js: J, hooks: &J::Value, tools: J::Value) -> JsResult<J> {
    let list = js.array(&[])?;
    let catalog = if !js.is_undefined(&tools) && is_catalog(js, &tools)? {
        tools.clone()
    } else {
        js.undefined()
    };
    let data = js.record(&[("list", list.clone()), ("catalog", catalog)])?;
    let effect = bind_callback(js, &data, move |[data, effect, name]| {
        let catalog = js.get(&data, "catalog")?;
        if js.equal(&effect, &js.string("catalog")) {
            return js.opt_call(&catalog, "names", &[]);
        }
        let tool = js.opt_call(&catalog, "get", &[name])?;
        if !js.is_undefined(&tool) {
            js.call(&js.get(&data, "list")?, "push", &[tool])?;
        }
        Ok(js.undefined())
    })?;
    let selected = policy(js, hooks, "cap.list", [js.null(), effect])?;
    if js.truthy(&selected) {
        Ok(list)
    } else if js.nullish(&tools) {
        js.array(&[])
    } else {
        Ok(tools)
    }
}

fn code<J: Js>(js: J, hooks: &J::Value, options: &J::Value) -> JsResult<J> {
    let config = js.get(&js.get(options, "lead")?, "experimentalCodeMode")?;
    let inherit = !js.equal(&js.get(options, "inheritLeadTools")?, &js.boolean(false));
    let name = if js.truthy(&config) && !js.equal(&config, &js.boolean(true)) {
        js.get(&config, "toolName")?
    } else {
        js.undefined()
    };
    let name = if js.nullish(&name) { js.string("run_code") } else { name };
    let facts = js.record(&[
        ("inherit", js.boolean(inherit)),
        ("present", js.boolean(js.truthy(&config))),
        ("name", name),
        ("excluded", js.get(options, "leadOnlyTools")?),
    ])?;
    let selected = policy(js, hooks, "cap.code", [facts, js.undefined()])?;
    Ok(if js.truthy(&selected) { config } else { js.undefined() })
}
