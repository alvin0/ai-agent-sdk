use ai_agent_sdk_core::interop::{self, TeamWakeState as Wake};
use napi::bindgen_prelude::{Function, Result};
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct TeamWakeState {
    inner: Wake,
}

#[napi]
impl TeamWakeState {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn request(&mut self, sequence: f64, has_task: bool) -> bool {
        self.inner.request(sequence, has_task)
    }

    #[napi]
    pub fn requested(&self) -> f64 {
        self.inner.requested()
    }

    #[napi]
    pub fn pending(&self) -> bool {
        self.inner.pending()
    }

    #[napi]
    pub fn consume(&mut self, through: f64) {
        self.inner.consume(through);
    }

    #[napi]
    pub fn cancel_remaining(&mut self, already_reported: bool) -> bool {
        self.inner.cancel_remaining(already_reported)
    }

    #[napi]
    pub fn confirm_idle(&self, observed: f64) -> bool {
        self.inner.confirm_idle(observed)
    }
}

#[napi(ts_args_type = "phase: number, read: (fact: number) => boolean")]
pub fn team_progress_decision(phase: u32, read: Function<'_, u32, bool>) -> Result<u32> {
    interop::team_progress_decision(phase, |fact| read.apply((), fact))
}

#[napi]
pub fn team_progress_report_action(busy: bool, elapsed: f64, stall_threshold: f64) -> u32 {
    interop::team_progress_report_action(busy, elapsed, stall_threshold)
}

#[napi]
pub fn team_progress_stop_blocks(reason: String) -> bool {
    interop::team_progress_stop_blocks(&reason)
}

#[derive(Default)]
#[napi]
pub struct TeamSurface {
    inner: ai_agent_sdk_core::team::TeamSurface,
}

#[napi]
impl TeamSurface {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn dispatch(
        &self,
        operation: String,
        input: String,
        effect: Function<'_, napi::bindgen_prelude::FnArgs<(String, String)>, String>,
    ) -> Result<String> {
        self.inner
            .binding(&operation, &input, |kind, payload| {
                effect
                    .call(napi::bindgen_prelude::FnArgs::from((kind.into(), payload)))
                    .map_err(|error| error.to_string())
            })
            .map_err(|error| napi::Error::from_reason(error.to_string()))
    }
}
