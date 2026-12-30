//! Project large results before milestone selection. An exposure requires an admitted request.
mod messages;
use super::{Controller, Error, Message, Messages, Preparation, ProjectionInput};
use crate::{
    memory::optimizer::{Candidate, Metric, Policy, Port, Record, Stored},
    tool_output::{
        reduction::{EvidenceInput, EvidenceReduction, EvidenceStatus, diagnostic_line_numbers},
        spill::{SpillContext, SpillRecord, SpillSlice},
    },
};
use std::{collections::HashMap, future::Future, sync::Arc};

/// A log identified by application code. No extra lines are mandatory by default.
#[derive(Clone, Debug)]
pub struct LogInfo {
    /// The producer's actual result. Use Unknown for logs with no recorded status.
    pub status: EvidenceStatus,
    /// One-based line numbers to retain in addition to the automatic diagnostics.
    pub required_lines: Vec<u32>,
}

/// Application effects. The optimizer decides when these run and whether a result can be used.
pub trait ObservationHost: Sync {
    /// Whether to offer logs for reduction. False by default.
    fn has_reducer(&self) -> bool;
    /// Identify a command log. A missing classifier returns None.
    fn identify(&self, name: &str, text: &str) -> Option<LogInfo>;
    /// Save the original text. Failure preserves the original content.
    fn save(&self, text: String, context: SpillContext) -> impl Future<Output = Result<SpillRecord, Error>> + Send;
    /// Read a page from the store, returning None on eviction.
    fn read(
        &self,
        locator: &str,
        offset: u32,
        limit: u32,
    ) -> impl Future<Output = Result<Option<SpillSlice>, Error>> + Send;
    /// Request and verify an extractive selection. Absent by default.
    fn reduce(&self, input: EvidenceInput) -> impl Future<Output = Option<EvidenceReduction>> + Send;
}

pub(super) type Observations = HashMap<String, Stored<LogInfo>>;

struct Projection<'a, H> {
    work: &'a Preparation<'a>,
    host: &'a H,
}

impl Controller {
    /// Count the original child positions on the final request only. A disposed controller ignores further requests.
    pub fn checkpoint(&self, messages: &[Arc<Message>]) {
        let mut state = self.state();
        if self.disposed.reason().is_some() || state.observations.is_empty() {
            return;
        }
        messages::expose(messages, &mut state.observations);
    }
}

impl Preparation<'_> {
    fn cancelled(&self) -> bool {
        self.controller.disposed.reason().is_some() || self.caller.reason().is_some()
    }

    pub(super) async fn observations(
        &self,
        journal: &ProjectionInput,
        messages: &[Arc<Message>],
        host: &impl ObservationHost,
    ) -> Result<Messages, Error> {
        let options = &self.controller.options;
        let width = |n| usize::try_from(n).unwrap_or(usize::MAX);
        let policy = Policy {
            threshold: width(options.observation_threshold_bytes),
            summary_bytes: width(options.summary_bytes),
            full_requests: width(options.full_requests),
            max_observations: width(options.max_observations),
            reduction_threshold: width(options.reduction_threshold_bytes),
            has_reducer: host.has_reducer(),
        };
        let projection = Projection { work: self, host };
        messages::project(&projection, journal, messages, &policy).await
    }
}

impl<H: ObservationHost> Port for Projection<'_, H> {
    type Error = Error;
    type Log = LogInfo;
    async fn read(&self, key: &str) -> Result<(Option<Stored<LogInfo>>, usize), Error> {
        let state = self.work.controller.state();
        Ok((state.observations.get(key).cloned(), state.observations.len()))
    }

    async fn log(&self, item: &Candidate) -> Result<Option<LogInfo>, Error> {
        Ok(self.host.identify(&item.tool_name, &item.text))
    }

    async fn save(&self, item: &Candidate) -> Option<Record> {
        let context = SpillContext {
            tool_name: item.tool_name.clone(),
            call_id: item.call_id.clone(),
        };
        let saved = self.host.save(item.text.clone(), context).await.ok()?;
        if self.work.cancelled() {
            return None;
        }
        Some(Record {
            bytes: usize::try_from(saved.bytes).ok()?,
            locator: saved.locator,
            retrieval: saved.retrieval,
        })
    }

    async fn retained(&self, locator: &str) -> bool {
        matches!(self.host.read(locator, 0, 1).await, Ok(Some(_))) && !self.work.cancelled()
    }

    async fn reduce(&self, text: &str, log: &LogInfo) -> Result<Option<String>, Error> {
        let input = EvidenceInput {
            text: text.to_owned(),
            status: log.status,
            required_lines: log.required_lines.clone(),
            cancel: self.work.cancel.clone(),
        };
        let result = self.host.reduce(input).await;
        Ok(result.and_then(|row| row.accepted.then_some(row.text)))
    }

    async fn persist(&self, key: &str, record: &Stored<LogInfo>) -> Result<(), Error> {
        let mut state = self.work.controller.state();
        if self.work.cancelled() {
            return Ok(());
        }
        let mut updated = record.clone();
        updated.exposures =
            crate::memory::optimizer::exposures(state.observations.get(key).map(|r| r.exposures), || {
                Ok::<_, Error>(updated.exposures)
            })?;
        state.observations.insert(key.to_owned(), updated);
        Ok(())
    }

    async fn metric(&self, metric: Metric) -> Result<(), Error> {
        let mut state = self.work.controller.state();
        if self.work.cancelled() {
            return Ok(());
        }
        let count = match metric {
            Metric::Packed => &mut state.metrics.packed_observations,
            Metric::Verified => &mut state.metrics.verified_reductions,
            Metric::Rejected => &mut state.metrics.rejected_reductions,
        };
        *count = count.saturating_add(1);
        Ok(())
    }

    async fn lines(&self, text: &str) -> Result<Vec<u32>, Error> {
        diagnostic_line_numbers(text)
    }
}
