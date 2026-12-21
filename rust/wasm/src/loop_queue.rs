use ai_agent_sdk_core::agent_loop::event_queue::AwaitedEventQueue as Queue;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct LoopEventQueue {
    inner: Queue,
}

#[wasm_bindgen]
impl LoopEventQueue {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn step(&mut self, event: u32) -> u32 {
        self.inner.step(event)
    }
}

use ai_agent_sdk_core::agent_loop::program::Program;

#[wasm_bindgen]
pub struct LoopProgram {
    inner: Program,
}

#[wasm_bindgen]
impl LoopProgram {
    #[wasm_bindgen(constructor)]
    pub fn new(maximum: f64) -> Self {
        Self {
            inner: Program::new(maximum),
        }
    }

    pub fn step(&mut self, operation: &str, input: &str) -> Result<String, wasm_bindgen::JsError> {
        self.inner
            .binding(operation, input)
            .map_err(|error| wasm_bindgen::JsError::new(&error.to_string()))
    }
}
