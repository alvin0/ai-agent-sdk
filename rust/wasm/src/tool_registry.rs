use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = toolRegistryBatch)]
pub fn tool_registry_batch(packet: &str) -> String {
    ai_agent_sdk_core::tool::registry::validate_batch(packet)
}

#[wasm_bindgen(js_name = preparedToolDispatch)]
pub fn prepared_tool_dispatch(packet: &str) -> String {
    ai_agent_sdk_core::tool::single::dispatch(packet)
}

#[wasm_bindgen(js_name = mcpToolFrame)]
pub fn mcp_tool_frame(packet: js_sys::JsString, limit: f64, output: bool) -> String {
    // A UTF-16 code unit takes at most three UTF-8 bytes, including
    // replacement characters. Only ambiguous frames need a linear copy.
    let bound = f64::from(packet.length()) * 3.0;
    if bound <= limit {
        return ai_agent_sdk_core::mcp::tool_frame("", limit, output);
    }
    ai_agent_sdk_core::mcp::tool_frame(&String::from(packet), limit, output)
}

#[wasm_bindgen(js_name = mcpToolProject)]
pub fn mcp_tool_project(packet: &str) -> Result<String, wasm_bindgen::JsError> {
    ai_agent_sdk_core::mcp::project_result(packet).map_err(|error| wasm_bindgen::JsError::new(&error.to_string()))
}
