use ai_agent_sdk_core::memory;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Default)]
pub struct CompactionState {
    inner: memory::CompactionState,
}

#[wasm_bindgen]
impl CompactionState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn state(&self) -> Box<[f64]> {
        Box::new(self.inner.state())
    }

    #[wasm_bindgen(js_name = restoreState)]
    pub fn restore_state(&mut self, state: &[f64]) -> Result<(), wasm_bindgen::JsError> {
        let state = <[f64; 4]>::try_from(state).map_err(crate::binding_error)?;
        self.inner.restore_state(state);
        Ok(())
    }

    #[wasm_bindgen(js_name = consumePressureCooldown)]
    pub fn consume_pressure_cooldown(&mut self) -> bool {
        self.inner.consume_pressure_cooldown()
    }

    #[wasm_bindgen(js_name = beginPressure)]
    pub fn begin_pressure(&mut self) {
        self.inner.begin_pressure();
    }

    #[wasm_bindgen(js_name = setPressureBackoff)]
    pub fn set_pressure_backoff(&mut self, steps: f64) {
        self.inner.set_pressure_backoff(steps);
    }

    #[wasm_bindgen(js_name = finishPressure)]
    pub fn finish_pressure(&mut self, estimated: f64, threshold: f64) {
        self.inner.finish_pressure(estimated, threshold);
    }

    #[wasm_bindgen(js_name = failPressure)]
    pub fn fail_pressure(&mut self) {
        self.inner.fail_pressure();
    }

    #[wasm_bindgen(js_name = isOverflowTurn)]
    pub fn is_overflow_turn(&self, turn: f64) -> bool {
        self.inner.is_overflow_turn(turn)
    }

    #[wasm_bindgen(js_name = resetOverflowTurn)]
    pub fn reset_overflow_turn(&mut self, turn: f64) {
        self.inner.reset_overflow_turn(turn);
    }

    #[wasm_bindgen(js_name = allowOverflow)]
    pub fn allow_overflow(&self, limit: f64) -> bool {
        self.inner.allow_overflow(limit)
    }

    #[wasm_bindgen(js_name = completeOverflow)]
    pub fn complete_overflow(&mut self) {
        self.inner.complete_overflow();
    }
}
