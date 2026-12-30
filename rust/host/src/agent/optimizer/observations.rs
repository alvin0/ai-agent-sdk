//! The host owns the store and application callbacks. The core owns exposure and reduction policy.
use super::ContextOptimizer;
use crate::{
    Error, EvidenceInput, EvidenceReducer, EvidenceReduction, LogInfo, Message,
    core::memory::archive::ObservationHost,
    reduce_evidence,
    spill::{SpillContext, SpillRecord, SpillSlice},
};
use std::sync::Arc;

pub(super) type Identify = Arc<dyn Fn(&str, &str) -> Option<LogInfo> + Send + Sync>;

impl ContextOptimizer {
    /// Identify a tool log by tool name and original text. By default no observations are classified as logs.
    #[must_use]
    pub fn log(mut self, identify: impl Fn(&str, &str) -> Option<LogInfo> + Send + Sync + 'static) -> Self {
        self.identify = Some(Arc::new(identify));
        self
    }

    /// Use verified line selections on identified logs. By default large outputs use a diagnostic preview.
    #[must_use]
    pub fn reducer(mut self, reducer: EvidenceReducer) -> Self {
        self.reducer = Some(reducer);
        self
    }

    /// Mark the messages in an accepted model request. Preparing the messages alone never counts as exposure.
    pub fn checkpoint(&self, messages: &[Arc<Message>]) {
        self.controller.checkpoint(messages);
    }
}

impl ObservationHost for ContextOptimizer {
    fn has_reducer(&self) -> bool {
        self.reducer.is_some()
    }

    fn identify(&self, name: &str, text: &str) -> Option<LogInfo> {
        self.identify.as_ref()?(name, text)
    }

    async fn save(&self, text: String, context: SpillContext) -> Result<SpillRecord, Error> {
        self.store.save(text, context).await
    }

    async fn read(&self, locator: &str, offset: u32, limit: u32) -> Result<Option<SpillSlice>, Error> {
        self.store.read(locator, offset, limit).await
    }

    async fn reduce(&self, input: EvidenceInput) -> Option<EvidenceReduction> {
        Some(reduce_evidence(input, self.reducer.as_ref()?, &[]).await)
    }
}
