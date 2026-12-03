use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::skill_activation;
use napi::Env;
use napi::bindgen_prelude::{Float64ArraySlice, Result};
use napi_derive::napi;

#[napi]
pub fn skill_activation_transition(loaded: bool, revision_matches: bool) -> u32 {
    skill_activation::skill_activation_transition(loaded, revision_matches) as u32
}

#[napi]
pub fn skill_restore_decision(available: bool, owner_matches: bool, resource_matches: bool) -> u32 {
    skill_activation::skill_restore_decision(available, owner_matches, resource_matches) as u32
}

#[napi]
pub fn skill_locator_revisions_equal(env: Env, words: Float64ArraySlice<'_>, split: u32) -> Result<bool> {
    let words = prepare_typed_array(&env, &words)?;
    let split = usize::try_from(split).map_err(binding_error)?;
    Ok(skill_activation::skill_locator_revisions_equal(&words, split))
}
