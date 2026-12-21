use ai_agent_sdk_core::tool_output::{schema, schema_tree};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = outputSchemaSupportedFacts)]
pub fn output_schema_supported_facts(facts: &[f64]) -> bool {
    schema::supported(facts)
}

#[wasm_bindgen(js_name = validateCapturedOutputSchema)]
pub fn validate_captured_output_schema(schema: &[f64], value: &[f64]) -> u32 {
    schema_tree::validate(schema, value) as u32
}

#[wasm_bindgen]
pub struct OutputSchemaValidator {
    inner: schema::OutputSchemaValidator,
}

#[wasm_bindgen]
impl OutputSchemaValidator {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            inner: schema::OutputSchemaValidator::default(),
        }
    }

    #[wasm_bindgen(js_name = visitLimit)]
    pub fn visit_limit(&self) -> u32 {
        schema::OutputSchemaValidator::visit_limit()
    }

    pub fn observe(&mut self, facts: &[f64], visits: u32) {
        self.inner.observe(facts, visits);
    }

    pub fn verdict(&self) -> u32 {
        self.inner.verdict() as u32
    }
}

impl Default for OutputSchemaValidator {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen(js_name = toolOutputSchemaSupported)]
pub fn tool_output_schema_supported(schema: &[f64]) -> bool {
    schema_tree::supports(schema)
}
