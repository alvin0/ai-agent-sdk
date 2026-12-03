use ai_agent_sdk_core::attempts;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct ModelAttemptSequence {
    inner: attempts::ModelAttemptSequence,
}

#[napi]
impl ModelAttemptSequence {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn reserve(&mut self) -> f64 {
        self.inner.reserve()
    }

    #[napi]
    pub fn usage_target(&self, open_attempts: f64, sole_open_number: f64) -> f64 {
        self.inner.usage_target(open_attempts, sole_open_number)
    }
}

#[napi]
pub fn terminal_attempt_coverage(not_sent: bool, complete_and_final: bool, has_counters: bool) -> u32 {
    attempts::terminal_attempt_coverage(not_sent, complete_and_final, has_counters) as u32
}

#[napi]
pub fn supplemented_attempt_coverage(previous: f64, invalid: bool, has_counters: bool) -> f64 {
    attempts::supplemented_attempt_coverage(previous, invalid, has_counters)
}
