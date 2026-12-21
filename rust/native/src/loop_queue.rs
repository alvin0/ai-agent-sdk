use ai_agent_sdk_core::agent_loop::event_queue::AwaitedEventQueue as Queue;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct LoopEventQueue {
    inner: Queue,
}

#[napi]
impl LoopEventQueue {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn step(&mut self, event: u32) -> u32 {
        self.inner.step(event)
    }
}

use ai_agent_sdk_core::agent_loop::program::Program;

#[napi]
pub struct LoopProgram {
    inner: Program,
}

#[napi]
impl LoopProgram {
    #[napi(constructor)]
    pub fn new(maximum: f64) -> Self {
        Self {
            inner: Program::new(maximum),
        }
    }

    #[napi]
    pub fn step(&mut self, operation: String, input: String) -> napi::Result<String> {
        self.inner
            .binding(&operation, &input)
            .map_err(|error| napi::Error::from_reason(error.to_string()))
    }
}
