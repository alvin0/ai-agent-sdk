use crate::binding_error;
use ai_agent_sdk_core::session;
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = validateSessionLimitFacts)]
pub fn validate_session_limit_facts(facts: &[f64], overflow: &str, exhausted: &str) -> Result<u32, JsError> {
    session::limits::session_limit_error(facts, overflow, exhausted).map_err(binding_error)
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(address: number) => boolean")]
    pub type OutstandingInputReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &OutstandingInputReader, receiver: &JsValue, address: f64) -> Result<bool, JsValue>;
}

#[wasm_bindgen(js_name = hasOutstandingSessionInput)]
pub fn has_outstanding_session_input(count: u32, reader: &OutstandingInputReader) -> Result<bool, JsValue> {
    session::has_outstanding_session_input(count, |index, fact| {
        reader.invoke(&JsValue::UNDEFINED, fact.address(index))
    })
}

#[derive(Default)]
#[wasm_bindgen]
pub struct SessionInputAdmission {
    inner: session::SessionInputAdmission,
}

#[wasm_bindgen]
impl SessionInputAdmission {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = inFlight)]
    pub fn in_flight(&self) -> bool {
        self.inner.in_flight()
    }

    #[wasm_bindgen]
    pub fn pending(&self) -> u32 {
        self.inner.pending() as u32
    }

    #[wasm_bindgen(js_name = setRound)]
    pub fn set_round(&mut self, in_flight: bool) {
        self.inner.set_round(in_flight);
    }

    #[wasm_bindgen]
    pub fn observe(&mut self, event: f64) -> Result<bool, JsError> {
        let event = session::SessionInputEvent::try_from(event).map_err(binding_error)?;
        Ok(self.inner.observe(event))
    }

    #[wasm_bindgen(js_name = recordQueued)]
    pub fn record_queued(&mut self, extending: bool) {
        self.inner.record_queued(extending);
    }

    #[wasm_bindgen(js_name = clearQueued)]
    pub fn clear_queued(&mut self) {
        self.inner.clear_queued();
    }

    #[wasm_bindgen(js_name = claimExtending)]
    pub fn claim_extending(&mut self) -> bool {
        self.inner.claim_extending()
    }
}

#[wasm_bindgen(js_name = admitRunGuards)]
pub fn admit_run_guards(packet: String) -> bool {
    ai_agent_sdk_core::run_engine::JsonSession::admit_run_guards(&packet)
}

#[wasm_bindgen(js_name = composeSessionSystem)]
pub fn compose_session_system(
    base: String,
    mode: String,
    commentary: String,
    overlay: Option<String>,
) -> Result<String, JsError> {
    ai_agent_sdk_core::run_engine::JsonSession::compose_system(
        base,
        (mode.get(1..).unwrap_or_default(), mode.starts_with('1')),
        &commentary,
        overlay.as_deref(),
    )
    .map_err(binding_error)
}

#[wasm_bindgen(js_name = admitSessionEntry)]
pub fn admit_session_entry(packet: String) -> String {
    ai_agent_sdk_core::run_engine::JsonSession::admit_entry(&packet)
}

#[wasm_bindgen(js_name = sessionHost)]
pub fn session_host(packet: String) -> Result<String, JsError> {
    ai_agent_sdk_core::run_engine::JsonSession::host_access(&packet).map_err(binding_error)
}

#[derive(Default)]
#[wasm_bindgen]
pub struct RunArgumentLeases(session::argument_leases::ArgumentLeases);

#[wasm_bindgen]
impl RunArgumentLeases {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn acquire(&mut self, slot: u32) -> Result<u32, JsError> {
        self.0.acquire(slot).map_err(binding_error)
    }

    #[wasm_bindgen]
    pub fn current(&self, slot: u32) -> Option<u32> {
        self.0.current(slot)
    }

    #[wasm_bindgen]
    pub fn retire(&mut self, slot: u32, ticket: Option<u32>) -> Vec<u32> {
        self.0.retire(slot, ticket)
    }
}
