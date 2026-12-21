use super::{Js, JsResult, activate, freeze, parse, render, resource};
use crate::js_glue::{agent::overlay, callback::bind_callback};
use serde_json::json;

pub(super) fn create<J: Js>(
    js: J,
    catalog: J::Value,
    options: J::Value,
    (lookup, hooks): (J::Value, J::Value),
) -> JsResult<J> {
    let data = js.record(&[
        ("catalog", catalog),
        ("options", options),
        ("lookup", lookup),
        ("hooks", hooks),
    ])?;
    let load = definition(js, &data, "load")?;
    let read = definition(js, &data, "read")?;
    let search = definition(js, &data, "search")?;
    let hooks = js.get_static(&data, "hooks")?;
    let mut tools = Vec::new();
    for tool in [load, search, read] {
        tools.push(js.call_static(&hooks, "markControl", &[tool])?);
    }
    freeze(js, js.array(&tools)?)
}

fn definition<J: Js>(js: J, data: &J::Value, kind: &'static str) -> JsResult<J> {
    let record = super::from_json(
        js,
        match kind {
            "load" => json!({
                 "name": "load_skill",
                "description": "Load the complete instructions for one available skill before following it.",
                "parameters": { "type": "object", "properties": { "skillId": { "type": "string" } },
                    "required": ["skillId"], "additionalProperties": false },
            }),
            "read" => json!({
                "name": "read_skill_resource",
                "description": "Read one text resource or one Markdown section bundled with a loaded skill.",
                "parameters": { "type": "object", "properties": {
                    "skillId": {"type": "string"}, "path": {"type": "string"},
                    "section": {"type": ["string", "null"],
                        "description": "Exact Markdown heading, or null for the whole file."},
                    "offset": {"type": "integer", "minimum": 0,
                        "description": "Character offset within the file or selected section."},
                    "maxChars": {"type": "integer", "minimum": 1,
                        "description": "Requested chunk size, capped by the agent policy."},
                }, "required": ["skillId", "path"], "additionalProperties": false },
            }),
            _ => json!({
                "name": "search_skill_resources",
                "description": concat!("Search resources from one skill already loaded with load_skill; ",
                    "never searches the whole catalog."),
                "parameters": { "type": "object", "properties": { "query": { "type": "string" },
                    "skillId": { "type": "string", "description": "One skill already activated with load_skill." } },
                    "required": ["query", "skillId"], "additionalProperties": false },
            }),
        },
    )?;
    js.set(
        &record,
        "parse",
        &js.function(move |[raw, _, _]| parse(js, kind, &raw))?,
    )?;
    let execute = bind_callback(js, data, move |[data, input, context]| {
        execute(js, &data, kind, (input, context))
    })?;
    js.set(&record, "execute", &execute)?;
    js.set(
        &record,
        "meta",
        &js.function(move |[_, input, _]| meta(js, kind, &input))?,
    )?;
    let options = js.get_static(data, "options")?;
    if !js.is_undefined(&js.get_static(&options, "operationTimeoutMs")?) {
        js.set(&record, "timeoutMs", &js.get_static(&options, "operationTimeoutMs")?)?;
    }
    js.call_static(&js.get_static(data, "hooks")?, "defineTool", &[record])
}

fn execute<J: Js>(js: J, data: &J::Value, kind: &'static str, (input, context): (J::Value, J::Value)) -> JsResult<J> {
    if kind != "load" {
        return resource::run(js, data, kind, (input, js.get_static(&context, "signal")?));
    }
    let data = data.clone();
    super::promise(js, |scope| async move {
        let id = js.get_static(&input, "skillId")?;
        let raw = js.invoke(&js.get_static(&data, "lookup")?, &js.undefined(), &[])?;
        let request = overlay(js, raw, &[("signal", js.get_static(&context, "signal")?)])?;
        let pending = activate(js, js.get_static(&data, "catalog")?, id, request)?;
        let skill = scope.wait_result(Ok(pending)).await?;
        render(
            js,
            &skill,
            &js.get_static(&js.get_static(&data, "options")?, "maxManifestChars")?,
        )
    })
}

fn meta<J: Js>(js: J, kind: &str, input: &J::Value) -> JsResult<J> {
    let id = js.get_static(input, "skillId")?;
    if kind == "search" {
        return js.record(&[("kind", js.string("skill-search")), ("skillId", id)]);
    }
    let path = if kind == "read" {
        let path = js.get_static(input, "path")?;
        let section = js.get_static(input, "section")?;
        if js.equal(&section, &js.null()) {
            path
        } else {
            js.call_static(&path, "concat", &[js.string("#"), section])?
        }
    } else {
        js.null()
    };
    js.record(&[("kind", js.string("skill")), ("skillId", id), ("resourcePath", path)])
}
