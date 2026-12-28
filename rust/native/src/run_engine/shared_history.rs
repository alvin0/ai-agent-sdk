use super::AgentSessionEngine;
use crate::binding_error;
use ai_agent_sdk_core::run_engine::{JsonHistory, JsonSession, WireFault};
use napi::{
    JsValue, Result,
    bindgen_prelude::{JsObjectValue, Unknown},
};
use napi_derive::napi;

#[napi]
pub struct ModelBody(pub(crate) ai_agent_sdk_core::provider_http::Feed);

#[napi]
pub struct RunHistoryHandle(Option<JsonHistory>);

impl RunHistoryHandle {
    fn active(&self) -> Result<&JsonHistory> {
        self.0
            .as_ref()
            .ok_or_else(|| binding_error("Unsupported journal candidate"))
    }
}

#[napi]
impl RunHistoryHandle {
    #[napi(constructor)]
    pub fn new(config: String, receipt: Unknown<'_>) -> Result<Self> {
        // N-API factories look up and instantiate a second JS class. Use
        // the original constructor and touch the output only on fallback.
        if config.starts_with('[') {
            let journal = JsonHistory::capture_first(&config).map_err(binding_error)?;
            if journal.is_none() {
                receipt.coerce_to_object()?.set_named_property("unsupported", true)?;
            }
            return Ok(Self(journal));
        }
        JsonHistory::new(&config)
            .map(|journal| Self(Some(journal)))
            .map_err(binding_error)
    }

    #[napi]
    pub fn capture_receipt(&self, input: String, facts: u32, arrays: u32) -> Result<String> {
        self.active()?
            .capture_receipt(&input, facts, arrays)
            .map_err(binding_error)
    }

    #[napi]
    pub fn capture_entry(&self, input: String, facts: u32, arrays: u32) -> Result<f64> {
        self.active()?
            .capture_entry(&input, facts, arrays)
            .map_err(binding_error)
    }

    #[napi]
    pub fn snapshot(&self) -> Result<String> {
        self.active()?.snapshot().map_err(binding_error)
    }

    #[napi]
    pub fn history_view(&self, input: String) -> Result<String> {
        self.active()?.view(&input).map_err(binding_error)
    }

    #[napi]
    pub fn history_append(&mut self, input: String) -> Result<String> {
        self.active()?.append(&input).map_err(binding_error)
    }

    #[napi]
    pub fn history_generation(&self) -> Result<u32> {
        self.active()?.generation().map_err(binding_error)
    }
}

impl AgentSessionEngine {
    pub(super) fn with_journal<T>(
        &mut self,
        operation: impl FnOnce(&mut JsonSession) -> std::result::Result<T, WireFault>,
    ) -> Result<T> {
        self.live()?;
        let session = self.0.as_mut().ok_or_else(|| binding_error("Closed agent session"))?;
        session.with_history(self.1.as_ref(), operation).map_err(binding_error)
    }
    pub(super) fn with_compaction<T>(
        &mut self,
        operation: impl FnOnce(&mut JsonSession) -> std::result::Result<T, WireFault>,
    ) -> Result<T> {
        self.live()?;
        let session = self.0.as_mut().ok_or_else(|| binding_error("Closed agent session"))?;
        session
            .with_compaction_history(self.1.as_ref(), operation)
            .map_err(binding_error)
    }
}

#[napi]
impl AgentSessionEngine {
    #[napi]
    pub fn start_attached(&mut self, input: String, events: f64, bytes: f64) -> Result<String> {
        self.with_journal(|session| session.start_attached(&input, events, bytes))
    }

    #[napi]
    pub fn history_view(&self, input: String) -> Result<String> {
        self.live()?.history_view(&input).map_err(binding_error)
    }

    #[napi]
    pub fn history_append(&mut self, input: String) -> Result<String> {
        self.live_mut()?.history_append(&input).map_err(binding_error)
    }

    #[napi]
    pub fn history_generation(&self) -> u32 {
        self.0.as_ref().map_or(0, JsonSession::history_generation)
    }

    #[napi]
    pub fn attach_history(&mut self, history: &RunHistoryHandle) -> Result<()> {
        self.live()?;
        if self.1.is_some() {
            return Err(binding_error("The session already has a shared journal"));
        }
        self.1 = Some(history.active()?.clone());
        Ok(())
    }

    #[napi]
    pub fn start_turn(&mut self, input: String, history: &mut RunHistoryHandle) -> Result<String> {
        if !std::mem::take(&mut self.2) {
            return Err(binding_error("Turn admission already consumed"));
        }
        let (session, output) = JsonSession::open_turn(history.active()?, &input).map_err(binding_error)?;
        self.0 = Some(session);
        self.1 = Some(history.active()?.clone());
        Ok(output)
    }

    #[napi]
    pub fn resume_text(&mut self, index: u32, text: String, times: Vec<f64>) -> Result<String> {
        self.with_journal(|session| session.resume_text(index, text, &times))
    }

    #[napi]
    pub fn resume_body(&mut self, feed: &ModelBody, times: Vec<f64>, bytes: Option<Unknown<'_>>) -> Result<String> {
        let data = bytes.map(crate::js_glue::body_bytes).transpose()?;
        self.with_journal(|session| session.resume_body(&feed.0, data, &times))
    }

    #[napi]
    pub fn resume_turn(&mut self, kind: u32, id: u32, data: String) -> Result<String> {
        self.with_journal(|session| session.advance_turn(kind, id, &data))
    }
}

#[napi]
pub fn history_admission(packet: String) -> String {
    ai_agent_sdk_core::history::storage::admission(&packet)
}
