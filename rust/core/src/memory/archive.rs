//! Lifetime and admission for a single history. No state lock spans an archive call.
mod context;
pub use context::{Projection, ProjectionInput};
mod observations;
pub use observations::{LogInfo, ObservationHost};
mod options;
mod projection;

use crate::{
    model::Message,
    run_engine::{
        agent::{Cancel, Error},
        estimate::estimate_message_tokens,
    },
};
use futures_util::future::{Either, select};
pub use options::{ArchiveRequest, ContextMilestone, ContextOptimizationMetrics, ContextOptimizerOptions};
use std::{
    collections::HashSet,
    future::Future,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard},
};

/// Shared state of one optimizer. Do not reuse it after resetting or resuming a session.
pub struct Controller {
    options: ContextOptimizerOptions,
    inner: Mutex<State>,
    disposed: Cancel,
}

#[derive(Default)]
struct State {
    scope: Option<String>,
    active: Option<Cancel>,
    ids: HashSet<String>,
    pending: Vec<ContextMilestone>,
    completed: Vec<projection::Group>,
    through: u32,
    observations: observations::Observations,
    metrics: ContextOptimizationMetrics,
}

fn id(message: &Message) -> &str {
    message
        .extra
        .get("id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

type Messages = Vec<Arc<Message>>;

fn cost(messages: &[Arc<Message>]) -> Result<u64, Error> {
    messages
        .iter()
        .try_fold(0u64, |total, m| Ok(total.saturating_add(estimate_message_tokens(m)?)))
}

impl Controller {
    /// Check all limits before accepting any work.
    pub fn new(options: ContextOptimizerOptions) -> Result<Self, Error> {
        options.validate()?;
        Ok(Self {
            options,
            inner: Mutex::default(),
            disposed: Cancel::new(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Accept one proposal for the next preparation. Rejected submissions do not consume an ID.
    pub fn submit(&self, item: ContextMilestone) -> Result<(), Error> {
        let mut state = self.state();
        let full = u32::try_from(state.ids.len()).unwrap_or(u32::MAX) >= self.options.max_milestones;
        item.check(self.disposed.reason().is_some(), full, state.ids.contains(&item.id))
            .map_err(|e| Error::config(e.message))?;
        state.ids.insert(item.id.clone());
        state.pending.push(item);
        Ok(())
    }

    /// Return lifetime counts, including earlier preparations.
    pub fn metrics(&self) -> ContextOptimizationMetrics {
        self.state().metrics
    }

    /// Cancel the active projection and drop retained ranges. Later calls pass messages through.
    pub fn dispose(&self) {
        self.disposed.cancel("Context optimizer disposed");
        let mut state = self.state();
        state.pending.clear();
        state.completed.clear();
        state.ids.clear();
        state.observations.clear();
        let active = state.active.clone();
        drop(state);
        if let Some(cancel) = active {
            cancel.cancel("Context optimizer disposed");
        }
    }

    fn begin(&self, journal: &ProjectionInput, caller: Cancel) -> Result<Option<Preparation<'_>>, Error> {
        let mut state = self.state();
        let identity = super::optimizer_policy::admission(
            self.disposed.reason().is_some(),
            state.active.is_some(),
            state.scope.as_ref().map(|_| &state.scope),
            || Ok::<_, Error>(journal.owner.clone()),
        )?
        .map_err(Error::config)?;
        let Some(identity) = identity else {
            return Ok(None);
        };
        state.scope = identity;
        let cancel = Cancel::new();
        state.active = Some(cancel.clone());
        Ok(Some(Preparation {
            controller: self,
            cancel,
            caller,
            settled: false,
        }))
    }

    /// Prepare one projection using the unmodified snapshot for archiving. Only one preparation may be in flight.
    pub async fn prepare<F, Fut>(
        &self,
        journal: &ProjectionInput,
        messages: &[Arc<Message>],
        inputs: (Cancel, Option<F>, &impl ObservationHost),
    ) -> Result<Messages, Error>
    where
        F: Fn(ArchiveRequest) -> Fut,
        Fut: Future<Output = Result<(), Error>>,
    {
        let Some(mut work) = self.begin(journal, inputs.0.clone())? else {
            return Ok(messages.to_vec());
        };
        let (caller, archive, host) = inputs;
        let outcome = {
            let disposed = pin!(self.disposed.cancelled());
            let aborted = pin!(caller.cancelled());
            let signals = select(disposed, aborted);
            let projection = crate::memory::optimizer_policy::prepare(
                work.observations(journal, messages, host),
                |observed| projection::run(&work, journal, (messages, observed), archive),
                || Ok(self.disposed.reason().is_some()),
                || match caller.reason() {
                    Some(reason) => Err(Error::Cancelled { reason: reason.into() }),
                    None => Ok(()),
                },
            );
            let projection = pin!(projection);

            match select(signals, projection).await {
                Either::Left((Either::Left(_), _)) => Ok(messages.to_vec()),
                Either::Left((Either::Right((reason, _)), _)) => {
                    work.cancel.cancel(reason);
                    Err(Error::Cancelled { reason: reason.into() })
                }
                Either::Right((Ok(None), _)) => Ok(messages.to_vec()),
                Either::Right((Ok(Some(output)), _)) => work.finish(messages, output),
                Either::Right((Err(error), _)) => Err(error),
            }
        };
        work.settled = true;
        outcome
    }
}

struct Preparation<'a> {
    controller: &'a Controller,
    cancel: Cancel,
    caller: Cancel,
    settled: bool,
}

impl Preparation<'_> {
    fn finish(&self, input: &[Arc<Message>], output: Messages) -> Result<Messages, Error> {
        if self.controller.disposed.reason().is_some() {
            return Ok(input.to_vec());
        }
        let delta = cost(input)?.saturating_sub(cost(&output)?);
        let mut state = self.controller.state();
        if self.controller.disposed.reason().is_some() {
            return Ok(input.to_vec());
        }
        state.metrics.estimated_tokens_saved = state.metrics.estimated_tokens_saved.saturating_add(delta);
        Ok(output)
    }
}

impl Drop for Preparation<'_> {
    fn drop(&mut self) {
        self.controller.state().active = None;
        if let Some(reason) = self.controller.disposed.reason().or_else(|| self.caller.reason()) {
            self.cancel.cancel(reason);
        } else if !self.settled {
            self.cancel.cancel("context preparation ended");
        }
    }
}
