//! The control that reads a stored tool output, offered next to the run's tools.
use super::{Js, JsResult};

const READER: &str = "read_tool_output";

pub(in crate::js_glue) fn with_reader<J: Js>(js: J, host: &J::Value, tools: J::Value, store: J::Value) -> JsResult<J> {
    if js.is_undefined(&store) {
        return Ok(tools);
    }
    let reserved = js.string(READER);
    for tool in js.elements(&tools)? {
        if js.equal(&js.get_static(&tool, "name")?, &reserved) {
            let message = format!("tool name \"{READER}\" is reserved by the selected agent mode");
            return Err(js.error("Error", &message));
        }
    }
    let reader = js.call_static(host, "spillReader", &[store])?;
    js.call_static(&tools, "concat", &[reader])
}
