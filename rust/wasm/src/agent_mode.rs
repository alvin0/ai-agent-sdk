use ai_agent_sdk_core::agent_mode::answer;
use ai_agent_sdk_core::agent_mode::{self, Fact};
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => number")]
    pub type FactReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &FactReader, receiver: &JsValue, fact: u32) -> Result<f64, JsValue>;
}

fn read(callback: &FactReader, fact: Fact) -> Result<f64, JsValue> {
    callback.invoke(&JsValue::UNDEFINED, fact as u32)
}

#[wasm_bindgen(js_name = deepModeDecision)]
pub fn deep_mode_decision(callback: &FactReader, limit: f64) -> Result<u32, JsValue> {
    agent_mode::deep_mode_decision(|fact| read(callback, fact), limit).map(|decision| decision as u32)
}

#[wasm_bindgen(js_name = agentModeCompletionGate)]
pub fn agent_mode_completion_gate(basic: bool, callback: &FactReader) -> Result<bool, JsValue> {
    agent_mode::completion_eligible(basic, |fact| read(callback, fact))
}

#[wasm_bindgen(js_name = agentModeSubmissionGate)]
pub fn agent_mode_submission_gate(callback: &FactReader) -> Result<bool, JsValue> {
    agent_mode::submission_allowed(|fact| read(callback, fact))
}

#[wasm_bindgen(js_name = agentModeProgressGate)]
pub fn agent_mode_progress_gate(candidate: bool, callback: &FactReader) -> Result<u32, JsValue> {
    agent_mode::progress_decision(candidate, |fact| read(callback, fact)).map(|decision| decision as u32)
}

#[wasm_bindgen(js_name = agentAnswerHold)]
pub fn agent_answer_hold(prefix: bool, leading_marker: bool) -> bool {
    answer::hold_marker_text(prefix, leading_marker)
}

#[wasm_bindgen(js_name = agentAnswerDirective)]
pub fn agent_answer_directive(phase: u32, callback: &FactReader) -> Result<u32, JsValue> {
    let phase = answer::AnswerPhase::try_from(phase).map_err(|error| JsValue::from(crate::binding_error(error)))?;
    answer::answer_directive(phase, |fact| callback.invoke(&JsValue::UNDEFINED, fact as u32))
        .map(|directive| directive as u32)
}
