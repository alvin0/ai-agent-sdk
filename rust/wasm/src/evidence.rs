use ai_agent_sdk_core::tool_output::evidence;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = evidenceDiagnosticLines)]
pub fn evidence_diagnostic_lines(classification: &[u8]) -> Box<[u32]> {
    evidence::diagnostic_lines(classification).into_boxed_slice()
}

#[wasm_bindgen]
pub struct EvidenceSelection {
    inner: evidence::EvidenceSelection,
}

#[wasm_bindgen]
impl EvidenceSelection {
    #[wasm_bindgen(constructor)]
    pub fn new(line_count: u32) -> Self {
        Self {
            inner: evidence::EvidenceSelection::new(line_count),
        }
    }

    #[wasm_bindgen(js_name = acceptLine)]
    pub fn accept_line(&mut self, line: f64) -> bool {
        self.inner.accept_line(line)
    }

    pub fn selected(&self) -> Box<[u32]> {
        self.inner.selected().into()
    }

    pub fn covers(&self, required: &[u32]) -> bool {
        self.inner.covers(required)
    }
}
