use super::{AgentSessionEngine, RunEventsHandle, error};
use ai_agent_sdk_core::run_engine::{JsonHistory, JsonSession, WireFault};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct ModelBody(pub(crate) ai_agent_sdk_core::provider_http::Feed);

#[wasm_bindgen]
pub struct RunHistoryHandle(JsonHistory);

impl RunHistoryHandle {
    pub(super) fn shared(&self) -> JsonHistory {
        self.0.clone()
    }
}

#[wasm_bindgen]
impl RunHistoryHandle {
    #[wasm_bindgen(constructor)]
    pub fn new(config: &str) -> Result<RunHistoryHandle, JsError> {
        crate::heap::prepare(config.len());
        JsonHistory::new(config).map(Self).map_err(error)
    }

    #[wasm_bindgen(js_name = captureFirst)]
    pub fn capture_first(input: &str) -> Result<Option<RunHistoryHandle>, JsError> {
        JsonHistory::capture_first(input)
            .map(|candidate| candidate.map(Self))
            .map_err(error)
    }

    #[wasm_bindgen(js_name = captureReceipt)]
    pub fn capture_receipt(&self, input: &str, facts: u32, arrays: u32) -> Result<String, JsError> {
        self.0.capture_receipt(input, facts, arrays).map_err(error)
    }

    #[wasm_bindgen(js_name = captureEntry)]
    pub fn capture_entry(&self, input: &str, facts: u32, arrays: u32) -> Result<f64, JsError> {
        self.0.capture_entry(input, facts, arrays).map_err(error)
    }

    pub fn snapshot(&self) -> Result<String, JsError> {
        self.0.snapshot().map_err(error)
    }

    #[wasm_bindgen(js_name = historyView)]
    pub fn history_view(&self, input: &str) -> Result<String, JsError> {
        self.0.view(input).map_err(error)
    }

    #[wasm_bindgen(js_name = historyAppend)]
    pub fn history_append(&mut self, input: &str) -> Result<String, JsError> {
        self.0.append(input).map_err(error)
    }

    #[wasm_bindgen(js_name = historyGeneration)]
    pub fn history_generation(&self) -> Result<u32, JsError> {
        self.0.generation().map_err(error)
    }
}

impl AgentSessionEngine {
    pub(super) fn with_journal<T>(
        &mut self,
        operation: impl FnOnce(&mut JsonSession) -> Result<T, WireFault>,
    ) -> Result<T, JsError> {
        let session = self.0.as_mut().ok_or_else(|| error("Closed agent session"))?;
        session.with_history(self.1.as_ref(), operation).map_err(error)
    }
    pub(super) fn with_compaction<T>(
        &mut self,
        operation: impl FnOnce(&mut JsonSession) -> Result<T, WireFault>,
    ) -> Result<T, JsError> {
        let session = self.0.as_mut().ok_or_else(|| error("Closed agent session"))?;
        session
            .with_compaction_history(self.1.as_ref(), operation)
            .map_err(error)
    }
}

#[wasm_bindgen]
impl AgentSessionEngine {
    #[wasm_bindgen(js_name = startStream)]
    pub fn start_stream(&mut self, input: &str, events: &RunEventsHandle) -> Result<String, JsError> {
        crate::heap::prepare(input.len());
        self.with_journal(|session| session.start_stream(input, &events.0))
    }

    #[wasm_bindgen(js_name = startAttached)]
    pub fn start_attached(&mut self, input: &str, events: f64, bytes: f64) -> Result<String, JsError> {
        crate::heap::prepare(input.len());
        self.with_journal(|session| session.start_attached(input, events, bytes))
    }

    #[wasm_bindgen(js_name = attachHistory)]
    pub fn attach_history(&mut self, history: &RunHistoryHandle) -> Result<(), JsError> {
        self.live()?;
        if self.1.is_some() {
            return Err(error("The session already has a shared journal"));
        }
        self.1 = Some(history.shared());
        Ok(())
    }

    #[wasm_bindgen(js_name = startTurn)]
    pub fn start_turn(&mut self, input: &str, history: &mut RunHistoryHandle) -> Result<String, JsError> {
        crate::heap::prepare(input.len());
        if !std::mem::take(&mut self.2) {
            return Err(error("Turn admission already consumed"));
        }
        let (session, output) = JsonSession::open_turn(&history.0, input).map_err(error)?;
        self.0 = Some(session);
        self.1 = Some(history.shared());
        Ok(output)
    }

    #[wasm_bindgen(js_name = resumeText)]
    pub fn resume_text(&mut self, index: u32, text: String, times: &[f64]) -> Result<String, JsError> {
        self.with_journal(|session| session.resume_text(index, text, times))
    }

    #[wasm_bindgen(js_name = resumeBody)]
    pub fn resume_body(&mut self, feed: &ModelBody, times: &[f64], bytes: Option<Vec<u8>>) -> Result<String, JsError> {
        self.with_journal(|session| session.resume_body(&feed.0, bytes, times))
    }

    #[wasm_bindgen(js_name = resumeTurn)]
    pub fn resume_turn(&mut self, kind: u32, id: u32, data: &str) -> Result<String, JsError> {
        self.with_journal(|session| session.advance_turn(kind, id, data))
    }
}

#[wasm_bindgen(js_name = historyAdmission)]
pub fn history_admission(packet: String) -> String {
    ai_agent_sdk_core::history::storage::admission(&packet)
}
