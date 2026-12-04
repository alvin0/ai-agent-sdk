use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::{execution, protocol, routing, scheduling};
use napi::Env;
use napi::bindgen_prelude::{Float64ArraySlice, Function, Result, Uint32Array};
use napi_derive::napi;

#[napi]
pub fn retry_admission(flags: f64, retries: f64, max_retries: f64) -> Result<u32> {
    execution::retry::retry_admission(flags, retries, max_retries)
        .map(|admission| admission as u32)
        .map_err(binding_error)
}

#[napi]
pub fn retry_delay_plan(always: bool, requested: f64, max_delay: f64) -> f64 {
    execution::retry::retry_delay_plan(always, requested, max_delay)
}

#[napi]
pub fn retry_backoff_delay(env: Env, values: Float64ArraySlice<'_>) -> Result<f64> {
    let values = prepare_typed_array(&env, &values)?;
    execution::retry::retry_backoff_delay(&values).map_err(binding_error)
}

#[derive(Default)]
#[napi]
pub struct TurnDriver {
    inner: execution::TurnDriver,
}

#[napi]
impl TurnDriver {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn advance(&mut self, feedback: f64) -> Result<u32> {
        let feedback = execution::TurnFeedback::try_from(feedback).map_err(binding_error)?;
        let action = self.inner.advance(feedback).map_err(binding_error)?;
        Ok(action as u32)
    }
}

#[napi]
pub fn round_decision(flags: f64) -> Result<u32> {
    execution::policy::round_decision(flags)
        .map(|decision| decision as u32)
        .map_err(binding_error)
}

#[napi]
pub fn turn_exhaustion(flags: f64) -> Result<u32> {
    execution::policy::turn_exhaustion(flags)
        .map(|reason| reason as u32)
        .map_err(binding_error)
}

#[napi]
pub fn tool_reminder_cursor(env: Env, values: Float64ArraySlice<'_>, hard_limit: bool) -> Result<f64> {
    let values = prepare_typed_array(&env, &values)?;
    execution::reminders::tool_reminder_cursor(&values, hard_limit)
        .ok_or_else(|| binding_error("invalid tool reminder facts"))
}

#[napi]
pub fn token_reminder_cursor(limit: f64, used: f64, sent: f64) -> f64 {
    execution::reminders::token_reminder_cursor(limit, used, sent)
}

#[napi(ts_args_type = "workSteps: number, remaining: () => number")]
pub fn step_reminder_due(work_steps: f64, remaining: Function<'_, (), f64>) -> Result<bool> {
    execution::reminders::step_reminder_due(work_steps, || remaining.apply((), ()))
}

#[napi]
pub fn turn_steps_available(reason_allows_work: bool, work_steps: f64, limit: f64, aborted: bool) -> bool {
    execution::policy::turn_steps_available(reason_allows_work, work_steps, limit, aborted)
}

#[napi]
pub fn tool_round_stop(flags: f64) -> Result<u32> {
    execution::policy::tool_round_stop(flags)
        .map(|reason| reason as u32)
        .map_err(binding_error)
}

#[napi]
pub struct ToolAdmission {
    inner: scheduling::ToolAdmission,
}

#[napi]
impl ToolAdmission {
    #[napi(constructor)]
    pub fn new(limit: f64) -> Self {
        Self {
            inner: scheduling::ToolAdmission::new(limit),
        }
    }

    #[napi]
    pub fn reserve(&mut self, exempt: bool) -> bool {
        self.inner.reserve(exempt)
    }

    #[napi]
    pub fn settle(&mut self, exempt: bool, confirmed: bool) {
        self.inner.settle(exempt, confirmed);
    }

    #[napi(getter)]
    pub fn budgeted(&self) -> f64 {
        self.inner.budgeted()
    }
}

#[napi]
pub fn tool_schedule_action(mode: f64, started: f64, remaining: f64, limit: f64) -> Result<u32> {
    let mode = scheduling::ScheduleMode::try_from(mode).map_err(binding_error)?;
    Ok(scheduling::tool_schedule_action(mode, started, remaining, limit) as u32)
}

#[napi]
pub struct StreamAdmission {
    inner: protocol::StreamAdmission,
}

#[napi]
impl StreamAdmission {
    #[napi(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            inner: protocol::StreamAdmission::new(max_events, max_bytes),
        }
    }

    #[napi]
    pub fn accept(&mut self, serialized_bytes: f64, kind: f64, index: f64) -> Result<u32> {
        let kind = protocol::ChunkKind::try_from(kind).map_err(binding_error)?;
        Ok(self.inner.accept(serialized_bytes, kind, index) as u32)
    }

    #[napi]
    pub fn check(&mut self, serialized_bytes: f64) -> u32 {
        self.inner.check(serialized_bytes) as u32
    }

    #[napi]
    pub fn check_window(&mut self, events: f64, serialized_bytes: f64) -> f64 {
        self.inner.check_window(events, serialized_bytes)
    }

    #[napi]
    pub fn observe(&mut self, kind: f64, index: Option<f64>) -> Result<u32> {
        let kind = protocol::ChunkKind::try_from(kind).map_err(binding_error)?;
        Ok(self.inner.observe(kind, index) as u32)
    }
}

#[napi]
pub fn failover_classification(code: String) -> u32 {
    routing::classify_failure(&code) as u32
}

#[napi]
pub struct FailoverRoutes {
    inner: routing::FailoverRoutes,
}

#[napi]
impl FailoverRoutes {
    #[napi(constructor)]
    pub fn new(count: u32) -> Self {
        Self {
            inner: routing::FailoverRoutes::new(count),
        }
    }

    #[napi]
    pub fn order(&self, now: f64) -> Uint32Array {
        Uint32Array::from(self.inner.order(now))
    }

    #[napi]
    pub fn generation(&self, index: u32) -> f64 {
        self.inner.generation(index)
    }

    #[napi]
    pub fn succeed(&mut self, index: u32, generation: f64) {
        self.inner.succeed(index, generation);
    }

    #[napi]
    pub fn trip(&mut self, index: u32, now: f64, ms: f64) -> f64 {
        self.inner.trip(index, now, ms)
    }
}
