use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::session;
use napi::Env;
use napi::bindgen_prelude::{Float64ArraySlice, Function, Result};
use napi_derive::napi;

#[napi]
pub fn validate_session_limit_facts(
    env: Env,
    facts: Float64ArraySlice<'_>,
    overflow: String,
    exhausted: String,
) -> Result<u32> {
    let facts = prepare_typed_array(&env, &facts)?;
    session::limits::session_limit_error(&facts, &overflow, &exhausted).map_err(binding_error)
}

#[napi(ts_args_type = "count: number, read: (address: number) => boolean")]
pub fn has_outstanding_session_input(count: u32, callback: Function<'_, f64, bool>) -> Result<bool> {
    session::has_outstanding_session_input(count, |index, fact| callback.apply((), fact.address(index)))
}

#[derive(Default)]
#[napi]
pub struct SessionInputAdmission {
    inner: session::SessionInputAdmission,
}

#[napi]
impl SessionInputAdmission {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn in_flight(&self) -> bool {
        self.inner.in_flight()
    }

    #[napi]
    pub fn pending(&self) -> u32 {
        self.inner.pending() as u32
    }

    #[napi]
    pub fn set_round(&mut self, in_flight: bool) {
        self.inner.set_round(in_flight);
    }

    #[napi]
    pub fn observe(&mut self, event: f64) -> Result<bool> {
        let event = session::SessionInputEvent::try_from(event).map_err(binding_error)?;
        Ok(self.inner.observe(event))
    }

    #[napi]
    pub fn record_queued(&mut self, extending: bool) {
        self.inner.record_queued(extending);
    }

    #[napi]
    pub fn clear_queued(&mut self) {
        self.inner.clear_queued();
    }

    #[napi]
    pub fn claim_extending(&mut self) -> bool {
        self.inner.claim_extending()
    }
}

#[napi]
pub fn admit_run_guards(packet: String) -> bool {
    ai_agent_sdk_core::run_engine::JsonSession::admit_run_guards(&packet)
}

#[napi]
pub fn compose_session_system(
    base: String,
    mode: String,
    commentary: String,
    overlay: Option<String>,
) -> Result<String> {
    ai_agent_sdk_core::run_engine::JsonSession::compose_system(
        base,
        (mode.get(1..).unwrap_or_default(), mode.starts_with('1')),
        &commentary,
        overlay.as_deref(),
    )
    .map_err(binding_error)
}

#[napi]
pub fn admit_session_entry(packet: String) -> String {
    ai_agent_sdk_core::run_engine::JsonSession::admit_entry(&packet)
}

#[napi]
pub fn session_host(packet: String) -> Result<String> {
    ai_agent_sdk_core::run_engine::JsonSession::host_access(&packet).map_err(binding_error)
}

#[derive(Default)]
#[napi]
pub struct RunArgumentLeases(session::argument_leases::ArgumentLeases);

#[napi]
impl RunArgumentLeases {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn acquire(&mut self, slot: u32) -> Result<u32> {
        self.0.acquire(slot).map_err(binding_error)
    }

    #[napi]
    pub fn current(&self, slot: u32) -> Option<u32> {
        self.0.current(slot)
    }

    #[napi]
    pub fn retire(&mut self, slot: u32, ticket: Option<u32>) -> Vec<u32> {
        self.0.retire(slot, ticket)
    }
}
