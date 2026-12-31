//! Plain remote tool catalogs use one metadata packet, one schema probe,
//! and one set of callback entry points per generation.
use super::{
    Js, JsResult, policy,
    surface::is_json_object,
    surface_tools::{execute_remote_tool, hook},
};
use crate::js_glue::callback::bind_callback;
use crate::js_json_utf16::{decode_with, encode};
use crate::mcp::catalog;

pub(super) fn definitions<J: Js>(
    js: J,
    (hooks, owner): (&J::Value, &J::Value),
    prefix: &J::Value,
    selected: &J::Value,
) -> JsResult<J, Option<J::Value>> {
    let packet = hook(js, hooks, "catalogRows", std::slice::from_ref(selected))?;
    let Some(raw) = js.text(&packet) else { return Ok(None) };
    let Ok(rows) = serde_json::from_str::<Vec<(String, String)>>(&encode(&raw)) else {
        return Ok(None);
    };
    let Some(prefix) = js.text(prefix) else { return Ok(None) };
    // bindCatalog supplies a cloned object schema and callable execute
    // for every row. Prove the remaining registry facts here.
    let timeout = js.get_static(owner, "toolCallTimeoutMs")?;
    let timeout = if js.is_undefined(&timeout) {
        None
    } else {
        Some(js.numeric(&timeout).unwrap_or(f64::NAN))
    };
    let Some(projected) = catalog::project(&prefix, &rows, timeout) else {
        return Ok(None);
    };
    let metadata = serde_json::to_string(&projected).map_err(|error| js.error("Error", &error.to_string()))?;
    let metadata = js.parse(js.string(&decode_with(metadata, true)))?;
    let mut binding = js.get_static(owner, "catalogBinding")?;
    if js.is_undefined(&binding) {
        binding = callbacks(js, hooks, owner)?;
        js.set_static(owner, "catalogBinding", &binding)?;
    }
    hook(js, hooks, "bindCatalog", &[binding, selected.clone(), metadata]).map(Some)
}

fn callbacks<J: Js>(js: J, hooks: &J::Value, owner: &J::Value) -> JsResult<J> {
    js.record_static(&[
        ("hooks", hooks.clone()),
        ("owner", owner.clone()),
        (
            "parse",
            bind_callback(js, hooks, move |[hooks, raw, _]| {
                if !is_json_object(js, &hooks, &raw)? {
                    return Err(js.error("TypeError", "MCP tool arguments must be a JSON object"));
                }
                Ok(raw)
            })?,
        ),
        (
            "execute",
            js.function(move |[target, args, context]| execute_remote_tool(js, target, args, context))?,
        ),
        (
            "render",
            js.function(move |[value, _, _]| policy(js, "renderResult", js.record_static(&[("value", value)])?))?,
        ),
        (
            "meta",
            js.function(move |[target, _, _]| {
                let server = js.get(&js.get_static(&target, "owner")?, "serverName")?;
                let remote = js.get(&js.get_static(&target, "remote")?, "name")?;
                js.record_static(&[
                    ("kind", js.string("mcp")),
                    ("serverName", server),
                    ("remoteToolName", remote),
                ])
            })?,
        ),
    ])
}
