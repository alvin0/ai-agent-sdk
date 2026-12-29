use ai_agent_sdk_core::lifecycle;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct RuntimeLifecycle {
    inner: lifecycle::RuntimeLifecycle,
}

#[napi]
impl RuntimeLifecycle {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn status(&self) -> u32 {
        self.inner.status() as u32
    }

    #[napi]
    pub fn start_close(&mut self) {
        self.inner.start_close();
    }

    #[napi]
    pub fn complete_quiescence(&mut self) {
        self.inner.complete_quiescence();
    }

    #[napi]
    pub fn finish_close(&mut self) -> u32 {
        self.inner.finish_close() as u32
    }

    #[napi]
    pub fn quiescence_decision(&self, caller_aborted: bool, all_settled: bool) -> u32 {
        self.inner.quiescence_decision(caller_aborted, all_settled) as u32
    }
}

#[derive(Default)]
#[napi]
pub struct RuntimeLeaseState {
    inner: lifecycle::RuntimeLeaseState,
}

#[napi]
impl RuntimeLeaseState {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn is_open(&self) -> bool {
        self.inner.is_open()
    }

    #[napi]
    pub fn is_settled(&self) -> bool {
        self.inner.is_settled()
    }

    #[napi]
    pub fn seal(&mut self) -> bool {
        self.inner.seal()
    }

    #[napi]
    pub fn settle(&mut self) -> bool {
        self.inner.settle()
    }

    #[napi]
    pub fn complete_if_open(&mut self) -> bool {
        self.inner.complete_if_open()
    }
}

/// One allocation-free admission or close transition.
#[napi]
pub fn runtime_transition(snapshot: u32, event: u32, aborted: bool, settled: bool) -> u32 {
    ai_agent_sdk_core::composition::runtime_transition(snapshot, event, aborted, settled)
}

/// One allocation-free lease transition.
#[napi]
pub fn lease_transition(snapshot: u32, event: u32) -> u32 {
    ai_agent_sdk_core::composition::lease_transition(snapshot, event)
}
