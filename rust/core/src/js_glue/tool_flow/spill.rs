//! The control that reads a stored tool output, offered next to the run's tools.
use super::{Js, JsResult};

use crate::tool_output::spill::{SPILL_TOOL_NAME, read};

pub(in crate::js_glue) fn with_reader<J: Js>(js: J, host: &J::Value, tools: J::Value, store: J::Value) -> JsResult<J> {
    if !js.truthy(&store) {
        return Ok(tools);
    }
    let reserved = js.string(SPILL_TOOL_NAME);
    for tool in js.elements(&tools)? {
        let conflict = js.equal(&js.get_static(&tool, "name")?, &reserved);
        read::reserved(conflict).map_err(|message| js.error("Error", &message))?;
    }
    let reader = js.call_static(host, "spillReader", &[store])?;
    js.call_static(&tools, "concat", &[reader])
}
