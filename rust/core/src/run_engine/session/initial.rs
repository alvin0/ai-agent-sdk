//! An attached journal already owns its limits, durable rows, projection and indexes.
use super::{HistoryLog, JsonSession, SessionConfig, WireFault};

impl JsonSession {
    pub(super) fn initialize_log(
        config: &mut SessionConfig,
        supplied: Option<crate::run_engine::History>,
    ) -> Result<(HistoryLog, Vec<std::sync::Arc<crate::model::Message>>), WireFault> {
        if let Some(mut journal) = supplied {
            if config.images.is_some() {
                journal.0.configure_images(config.images.clone())?;
            }
            let messages = journal.0.messages().cloned().collect();
            return Ok((journal.0, messages));
        }
        let mut log = HistoryLog::new(std::mem::take(&mut config.history_limits)).map_err(WireFault::Run)?;
        log.configure_images(config.images.clone())?;
        log.caller = config.caller_history;
        let restored = config.restored_history.take();
        let history = restored.map(|rows| log.restore(rows)).transpose()?.unwrap_or_default();
        Ok((log, history))
    }
}
