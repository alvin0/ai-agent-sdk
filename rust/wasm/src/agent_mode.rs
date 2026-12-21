use ai_agent_sdk_core::agent_mode::{self, Fact, answer, definition};
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => number")]
    pub type FactReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &FactReader, receiver: &JsValue, fact: u32) -> Result<f64, JsValue>;

    #[wasm_bindgen(typescript_type = "(field: number, operation: number) => number")]
    pub type DefinitionReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke_definition(
        reader: &DefinitionReader,
        receiver: &JsValue,
        field: u32,
        operation: u32,
    ) -> Result<f64, JsValue>;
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

#[wasm_bindgen(js_name = agentDefinitionError)]
pub fn agent_definition_error(callback: &DefinitionReader) -> Result<u32, JsValue> {
    definition::first_invalid(|field, operation| {
        callback.invoke_definition(&JsValue::UNDEFINED, field as u32, operation as u32)
    })
}

#[wasm_bindgen(js_name = agentDefinitionTextValid)]
pub fn agent_definition_text_valid(units: &[u16], identifier: bool) -> bool {
    definition::valid_text(units, identifier)
}

#[wasm_bindgen(js_name = agentMarkerCheck)]
pub fn agent_marker_check(units: &[u16], test: u32) -> bool {
    answer::marker::check(units, test)
}

#[wasm_bindgen(js_name = agentMarkerProject)]
pub fn agent_marker_project(units: &[u16], mode: u32) -> Vec<u16> {
    answer::marker::project(units, mode)
}

#[wasm_bindgen(js_name = agentAnswerDirective)]
pub fn agent_answer_directive(phase: u32, callback: &FactReader) -> Result<u32, JsValue> {
    let phase = answer::AnswerPhase::try_from(phase).map_err(|error| JsValue::from(crate::binding_error(error)))?;
    answer::answer_directive(phase, |fact| callback.invoke(&JsValue::UNDEFINED, fact as u32))
        .map(|directive| directive as u32)
}

#[wasm_bindgen(js_name = agentStreamHeader)]
pub fn agent_stream_header(callback: &FactReader) -> Result<f64, JsValue> {
    ai_agent_sdk_core::agent_loop::validation::validate_header(|fact| callback.invoke(&JsValue::UNDEFINED, fact))
}
