use ai_agent_sdk_core::lifecycle;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct RuntimeLifecycle {
    inner: lifecycle::RuntimeLifecycle,
}

#[wasm_bindgen]
impl RuntimeLifecycle {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn status(&self) -> u32 {
        self.inner.status() as u32
    }

    #[wasm_bindgen(js_name = startClose)]
    pub fn start_close(&mut self) {
        self.inner.start_close();
    }

    #[wasm_bindgen(js_name = completeQuiescence)]
    pub fn complete_quiescence(&mut self) {
        self.inner.complete_quiescence();
    }

    #[wasm_bindgen(js_name = finishClose)]
    pub fn finish_close(&mut self) -> u32 {
        self.inner.finish_close() as u32
    }

    #[wasm_bindgen(js_name = quiescenceDecision)]
    pub fn quiescence_decision(&self, caller_aborted: bool, all_settled: bool) -> u32 {
        self.inner.quiescence_decision(caller_aborted, all_settled) as u32
    }
}

#[derive(Default)]
#[wasm_bindgen]
pub struct RuntimeLeaseState {
    inner: lifecycle::RuntimeLeaseState,
}

#[wasm_bindgen]
impl RuntimeLeaseState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = isOpen)]
    pub fn is_open(&self) -> bool {
        self.inner.is_open()
    }

    #[wasm_bindgen(js_name = isSettled)]
    pub fn is_settled(&self) -> bool {
        self.inner.is_settled()
    }

    #[wasm_bindgen]
    pub fn seal(&mut self) -> bool {
        self.inner.seal()
    }

    #[wasm_bindgen]
    pub fn settle(&mut self) -> bool {
        self.inner.settle()
    }

    #[wasm_bindgen(js_name = completeIfOpen)]
    pub fn complete_if_open(&mut self) -> bool {
        self.inner.complete_if_open()
    }
}

/// One allocation-free admission or close transition.
#[wasm_bindgen(js_name = runtimeTransition)]
pub fn runtime_transition(snapshot: u32, event: u32, aborted: bool, settled: bool) -> u32 {
    ai_agent_sdk_core::composition::runtime_transition(snapshot, event, aborted, settled)
}

/// One allocation-free lease transition.
#[wasm_bindgen(js_name = leaseTransition)]
pub fn lease_transition(snapshot: u32, event: u32) -> u32 {
    ai_agent_sdk_core::composition::lease_transition(snapshot, event)
}
