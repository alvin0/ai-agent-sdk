use napi_derive::napi;

#[napi]
pub fn tool_registry_batch(packet: String) -> String {
    ai_agent_sdk_core::tool::registry::validate_batch(&packet)
}

#[napi]
pub fn prepared_tool_dispatch(packet: String) -> String {
    ai_agent_sdk_core::tool::single::dispatch(&packet)
}

#[cfg(feature = "companion-mcp")]
#[napi]
pub fn mcp_tool_frame(packet: String, limit: f64, output: bool) -> String {
    ai_agent_sdk_core::mcp::tool_frame(&packet, limit, output)
}

#[cfg(feature = "companion-mcp")]
#[napi]
pub fn mcp_tool_project(packet: String) -> napi::Result<String> {
    ai_agent_sdk_core::mcp::project_result(&packet).map_err(|error| napi::Error::from_reason(error.to_string()))
}
