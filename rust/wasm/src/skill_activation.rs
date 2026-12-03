use crate::binding_error;
use ai_agent_sdk_core::skill_activation;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = skillActivationTransition)]
pub fn skill_activation_transition(loaded: bool, revision_matches: bool) -> u32 {
    skill_activation::skill_activation_transition(loaded, revision_matches) as u32
}

#[wasm_bindgen(js_name = skillRestoreDecision)]
pub fn skill_restore_decision(available: bool, owner_matches: bool, resource_matches: bool) -> u32 {
    skill_activation::skill_restore_decision(available, owner_matches, resource_matches) as u32
}

#[wasm_bindgen(js_name = skillLocatorRevisionsEqual)]
pub fn skill_locator_revisions_equal(words: &[f64], split: u32) -> Result<bool, JsError> {
    let split = usize::try_from(split).map_err(binding_error)?;
    Ok(skill_activation::skill_locator_revisions_equal(words, split))
}
