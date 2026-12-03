use ai_agent_sdk_core::context_section;
use napi::bindgen_prelude::{Function, Result};
use napi_derive::napi;

#[napi(ts_args_type = "read: (fact: number) => number, maxTextBytes: number")]
pub fn context_section_decision(read: Function<'_, u32, f64>, max_text_bytes: f64) -> Result<u32> {
    context_section::context_section_decision(|fact| read.apply((), fact as u32), max_text_bytes)
        .map(|decision| decision as u32)
}

#[napi]
pub fn context_section_needs_resync(adopted: bool, same_generation: bool) -> bool {
    context_section::context_section_needs_resync(adopted, same_generation)
}
