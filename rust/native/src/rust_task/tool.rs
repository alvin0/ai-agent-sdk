use super::{RustTask, sync_effects};
use napi::bindgen_prelude::Result;
use napi_derive::napi;

#[napi(js_name = "toolTimer")]
pub fn tool_timer(milliseconds: u32) -> Result<RustTask> {
    let task = ai_agent_sdk_core::tool::timer::task(milliseconds, sync_effects(None)?);
    Ok(RustTask::new(task))
}
