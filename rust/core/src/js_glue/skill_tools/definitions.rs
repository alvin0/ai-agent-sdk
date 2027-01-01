use super::{Js, JsResult, Kind, activate, freeze, parse, render, resource};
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
    let [load, search, read] = Kind::ORDER;
    let load = definition(js, &data, load)?;
    let read = definition(js, &data, read)?;
    let search = definition(js, &data, search)?;
    let hooks = js.get_static(&data, "hooks")?;
    let mut tools = Vec::new();
    for tool in [load, search, read] {
        tools.push(js.call_static(&hooks, "markControl", &[tool])?);
    }
    freeze(js, js.array(&tools)?)
}

fn definition<J: Js>(js: J, data: &J::Value, kind: Kind) -> JsResult<J> {
    let record = super::from_json(js, json!(kind.schema(None)))?;
    js.set(
        &record,
        "parse",
        &js.function(move |[raw, _, _]| parse(js, kind.operation(), &raw))?,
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

fn execute<J: Js>(js: J, data: &J::Value, kind: Kind, (input, context): (J::Value, J::Value)) -> JsResult<J> {
    if kind != Kind::Load {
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

fn meta<J: Js>(js: J, kind: Kind, input: &J::Value) -> JsResult<J> {
    let id = js.get_static(input, "skillId")?;
    let fields = kind.metadata(
        id,
        |s| js.string(s),
        |separator| {
            let Some(join) = separator else { return Ok(js.null()) };
            let path = js.get_static(input, "path")?;
            let section = js.get_static(input, "section")?;
            if js.equal(&section, &js.null()) {
                Ok(path)
            } else {
                js.call_static(&path, "concat", &[js.string(join), section])
            }
        },
    )?;
    js.record(&fields)
}
