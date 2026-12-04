use crate::binding_error;
use ai_agent_sdk_core::{execution, protocol, routing, scheduling};
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = retryAdmission)]
pub fn retry_admission(flags: f64, retries: f64, max_retries: f64) -> Result<u32, JsError> {
    execution::retry::retry_admission(flags, retries, max_retries)
        .map(|admission| admission as u32)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = retryDelayPlan)]
pub fn retry_delay_plan(always: bool, requested: f64, max_delay: f64) -> f64 {
    execution::retry::retry_delay_plan(always, requested, max_delay)
}

#[wasm_bindgen(js_name = retryBackoffDelay)]
pub fn retry_backoff_delay(values: &[f64]) -> Result<f64, JsError> {
    execution::retry::retry_backoff_delay(values).map_err(binding_error)
}

#[derive(Default)]
#[wasm_bindgen]
pub struct TurnDriver {
    inner: execution::TurnDriver,
}

#[wasm_bindgen]
impl TurnDriver {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn advance(&mut self, feedback: f64) -> Result<u32, JsError> {
        let feedback = execution::TurnFeedback::try_from(feedback).map_err(binding_error)?;
        let action = self.inner.advance(feedback).map_err(binding_error)?;
        Ok(action as u32)
    }
}

#[wasm_bindgen(js_name = roundDecision)]
pub fn round_decision(flags: f64) -> Result<u32, JsError> {
    execution::policy::round_decision(flags)
        .map(|decision| decision as u32)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = turnExhaustion)]
pub fn turn_exhaustion(flags: f64) -> Result<u32, JsError> {
    execution::policy::turn_exhaustion(flags)
        .map(|reason| reason as u32)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = turnStepsAvailable)]
pub fn turn_steps_available(reason_allows_work: bool, work_steps: f64, limit: f64, aborted: bool) -> bool {
    execution::policy::turn_steps_available(reason_allows_work, work_steps, limit, aborted)
}

#[wasm_bindgen(js_name = toolReminderCursor)]
pub fn tool_reminder_cursor(values: &[f64], hard_limit: bool) -> Result<f64, JsError> {
    execution::reminders::tool_reminder_cursor(values, hard_limit)
        .ok_or_else(|| binding_error("invalid tool reminder facts"))
}

#[wasm_bindgen(js_name = tokenReminderCursor)]
pub fn token_reminder_cursor(limit: f64, used: f64, sent: f64) -> f64 {
    execution::reminders::token_reminder_cursor(limit, used, sent)
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "() => number")]
    pub type RemainingWork;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn read_remaining(callback: &RemainingWork, receiver: &JsValue) -> Result<f64, JsValue>;
}

#[wasm_bindgen(js_name = stepReminderDue)]
pub fn step_reminder_due(work_steps: f64, remaining: &RemainingWork) -> Result<bool, JsValue> {
    execution::reminders::step_reminder_due(work_steps, || remaining.read_remaining(&JsValue::UNDEFINED))
}

#[wasm_bindgen(js_name = toolRoundStop)]
pub fn tool_round_stop(flags: f64) -> Result<u32, JsError> {
    execution::policy::tool_round_stop(flags)
        .map(|reason| reason as u32)
        .map_err(binding_error)
}

#[wasm_bindgen]
pub struct ToolAdmission {
    inner: scheduling::ToolAdmission,
}

#[wasm_bindgen]
impl ToolAdmission {
    #[wasm_bindgen(constructor)]
    pub fn new(limit: f64) -> Self {
        Self {
            inner: scheduling::ToolAdmission::new(limit),
        }
    }

    #[wasm_bindgen]
    pub fn reserve(&mut self, exempt: bool) -> bool {
        self.inner.reserve(exempt)
    }

    #[wasm_bindgen]
    pub fn settle(&mut self, exempt: bool, confirmed: bool) {
        self.inner.settle(exempt, confirmed);
    }

    #[wasm_bindgen(getter)]
    pub fn budgeted(&self) -> f64 {
        self.inner.budgeted()
    }
}

#[wasm_bindgen(js_name = toolScheduleAction)]
pub fn tool_schedule_action(mode: f64, started: f64, remaining: f64, limit: f64) -> Result<u32, JsError> {
    let mode = scheduling::ScheduleMode::try_from(mode).map_err(binding_error)?;
    Ok(scheduling::tool_schedule_action(mode, started, remaining, limit) as u32)
}

#[wasm_bindgen]
pub struct StreamAdmission {
    inner: protocol::StreamAdmission,
}

#[wasm_bindgen]
impl StreamAdmission {
    #[wasm_bindgen(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            inner: protocol::StreamAdmission::new(max_events, max_bytes),
        }
    }

    #[wasm_bindgen]
    pub fn accept(&mut self, serialized_bytes: f64, kind: f64, index: f64) -> Result<u32, JsError> {
        let kind = protocol::ChunkKind::try_from(kind).map_err(binding_error)?;
        Ok(self.inner.accept(serialized_bytes, kind, index) as u32)
    }

    pub fn check(&mut self, serialized_bytes: f64) -> u32 {
        self.inner.check(serialized_bytes) as u32
    }

    #[wasm_bindgen(js_name = checkWindow)]
    pub fn check_window(&mut self, events: f64, serialized_bytes: f64) -> f64 {
        self.inner.check_window(events, serialized_bytes)
    }

    pub fn observe(&mut self, kind: f64, index: Option<f64>) -> Result<u32, JsError> {
        let kind = protocol::ChunkKind::try_from(kind).map_err(binding_error)?;
        Ok(self.inner.observe(kind, index) as u32)
    }
}

#[wasm_bindgen(js_name = failoverClassification)]
pub fn failover_classification(code: &str) -> u32 {
    routing::classify_failure(code) as u32
}

#[wasm_bindgen]
pub struct FailoverRoutes {
    inner: routing::FailoverRoutes,
}

#[wasm_bindgen]
impl FailoverRoutes {
    #[wasm_bindgen(constructor)]
    pub fn new(count: u32) -> Self {
        Self {
            inner: routing::FailoverRoutes::new(count),
        }
    }

    #[wasm_bindgen]
    pub fn order(&self, now: f64) -> Box<[u32]> {
        self.inner.order(now).into_boxed_slice()
    }

    #[wasm_bindgen]
    pub fn generation(&self, index: u32) -> f64 {
        self.inner.generation(index)
    }

    #[wasm_bindgen]
    pub fn succeed(&mut self, index: u32, generation: f64) {
        self.inner.succeed(index, generation);
    }

    #[wasm_bindgen]
    pub fn trip(&mut self, index: u32, now: f64, ms: f64) -> f64 {
        self.inner.trip(index, now, ms)
    }
}
