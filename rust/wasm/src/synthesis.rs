use ai_agent_sdk_core::interop;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
pub struct TeamSynthesisGuard {
    inner: interop::TeamSynthesisGuard,
}

#[wasm_bindgen]
impl TeamSynthesisGuard {
    #[wasm_bindgen(constructor)]
    pub fn new(revision: f64, limit: f64) -> Self {
        Self {
            inner: interop::TeamSynthesisGuard::new(revision, limit),
        }
    }

    pub fn observe(&mut self, revision: f64, outstanding: f64) {
        self.inner.observe(revision, outstanding);
    }

    pub fn wake(&mut self) {
        self.inner.wake();
    }

    #[wasm_bindgen(getter)]
    pub fn used(&self) -> f64 {
        self.inner.used()
    }

    #[wasm_bindgen(getter)]
    pub fn exhausted(&self) -> bool {
        self.inner.exhausted()
    }
}
