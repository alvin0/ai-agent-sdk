use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::turn_config;
use napi::Env;
use napi::bindgen_prelude::{Float64ArraySlice, Result};
use napi_derive::napi;

#[napi]
pub fn validate_turn_bound_facts(
    env: Env,
    facts: Float64ArraySlice<'_>,
    overflow: String,
    exhausted: String,
) -> Result<u32> {
    let facts = prepare_typed_array(&env, &facts)?;
    Ok(turn_config::validate_turn_bound_facts(&facts, &overflow, &exhausted))
}
