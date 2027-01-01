use super::{Error, Session};
impl Session {
    /// Consume the conversation and return the committed journal without the session's memory.
    pub fn into_history(self) -> crate::run_engine::History {
        crate::run_engine::History(*self.state.log)
    }

    /// Journal and request substitutions since open or restore. None without a retention policy.
    pub fn image_retention_stats(&self) -> Result<Option<crate::run_engine::retention::ImageRetentionSnapshot>, Error> {
        Ok(self.state.log.image_stats()?)
    }

    /// All committed entries, including rows no longer visible in the current projection.
    pub fn history_entries(&self) -> impl DoubleEndedIterator<Item = &crate::run_engine::HistoryEntry> {
        self.state.log.views()
    }

    /// Current projection, in model order, with each message's durable sequence number.
    pub fn history_surface(&self) -> impl DoubleEndedIterator<Item = crate::run_engine::HistorySurfaceNode<'_>> {
        self.state.log.surface()
    }

    /// Number of replacements committed in the journal. A new conversation starts at zero.
    pub fn history_generation(&self) -> u32 {
        self.state.log.generation()
    }
}
