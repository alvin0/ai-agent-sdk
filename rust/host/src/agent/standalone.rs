//! Foreground summaries over caller-owned journals.
use super::{Resources, Session, SessionBuilder, cancellation::Signals, compact};
use crate::{Compacted, CompactionDecision, CompactionTrigger, Error, History, Message};
use crate::{
    CompactionEvent, CompactionStep,
    core::run_engine::agent::{CompactionAction, JournalLoan},
};
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

type Reply<T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send>>;
type Before = Box<dyn Fn(CompactionTrigger) -> Reply<CompactionDecision> + Send + Sync>;
type After = Box<dyn Fn(&Compacted) -> Reply<()> + Send + Sync>;

/// Compact a journal without running an agent turn. There are no callbacks by default.
pub struct ContextCompactor {
    session: Session,
    hooks: Hooks,
}

#[derive(Default)]
struct Hooks {
    observe: Option<Box<dyn Fn(CompactionEvent) -> Reply<()> + Send + Sync>>,
    before: Option<Before>,
    after: Option<After>,
}

impl SessionBuilder {
    /// Use this builder's instructions, tools, provider and compaction settings outside a turn.
    /// With compaction disabled all manual requests are no-ops.
    pub fn context_compactor(self) -> Result<ContextCompactor, Error> {
        Ok(ContextCompactor {
            session: self.open()?,
            hooks: Hooks::default(),
        })
    }
}

impl ContextCompactor {
    /// Replace the pre-compaction callback. The default is to proceed unchanged.
    pub fn before_compact<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(CompactionTrigger) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<CompactionDecision, Error>> + Send + 'static,
    {
        self.hooks.before = Some(Box::new(move |trigger| Box::pin(callback(trigger))));
        self
    }

    /// Run after a checkpoint is committed. A callback error cannot undo the checkpoint.
    /// No callback runs by default.
    pub fn after_compact<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(&Compacted) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.hooks.after = Some(Box::new(move |result| Box::pin(callback(result))));
        self
    }

    /// Receive start and end notifications for automatic attempts. No observer is installed by default.
    pub fn on_maintenance<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(CompactionEvent) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), Error>> + Send + 'static,
    {
        self.hooks.observe = Some(Box::new(move |event| Box::pin(callback(event))));
        self
    }

    /// Check pressure before a work step. With no known input limit this sends no request.
    pub async fn before_step(&mut self, history: &mut History, step: CompactionStep) -> Result<(), Error> {
        self.automatic(history, step, None).await.map(|_| ())
    }

    /// Return true to retry a context overflow after a successful checkpoint.
    /// Other failures, pre-cancelled steps and exhausted retry limits return false.
    pub async fn on_request_error(
        &mut self,
        history: &mut History,
        step: CompactionStep,
        error: &Error,
    ) -> Result<bool, Error> {
        self.automatic(history, step, Some(error)).await
    }

    async fn automatic(
        &mut self,
        history: &mut History,
        step: CompactionStep,
        error: Option<&Error>,
    ) -> Result<bool, Error> {
        let host = &self.session.resources;
        let mut loan = self.session.state.borrow_journal(history)?;
        let mut action = loan.maintain(&step, error);
        while let CompactionAction::Compact(trigger) = action {
            let result = tokio::select! {
                biased;
                reason=step.cancel.cancelled()=>Err(Error::Cancelled { reason: reason.into() }),
                result=self.hooks.perform(host,&mut loan,Operation {
                    trigger,pinned:&step.pinned_messages,timeout:step.timeout,
                })=>result,
            };
            action = loan.advance(result, &step.cancel)?;
        }
        Ok(action == CompactionAction::RetryRequest)
    }

    /// Compact an eligible prefix without a pressure check. Pass an empty slice for no pins.
    /// The deadline covers both callbacks and the provider. Dropping the future returns the journal.
    pub async fn compact_now(
        &mut self,
        history: &mut History,
        pinned: &[Arc<Message>],
        timeout: Duration,
    ) -> Result<Option<Compacted>, Error> {
        let mut loan = self.session.state.borrow_journal(history)?;
        let op = Operation {
            trigger: CompactionTrigger::Manual,
            pinned,
            timeout,
        };
        self.hooks.perform(&self.session.resources, &mut loan, op).await
    }
}

struct Operation<'a> {
    trigger: CompactionTrigger,
    pinned: &'a [Arc<Message>],
    timeout: Duration,
}

impl Hooks {
    async fn perform(
        &self,
        host: &Resources,
        loan: &mut JournalLoan<'_>,
        op: Operation<'_>,
    ) -> Result<Option<Compacted>, Error> {
        let timeout = op.timeout;
        let permit = host.owner.as_ref().map(|owner| owner.acquire()).transpose()?;
        let mut signals = Signals::default();
        signals.start(Some(host.requests.summary_timeout(timeout)))?;
        signals.parent = permit.as_ref().map(|permit| permit.signal());
        signals.check()?;
        let result = self.request(host, loan, (&mut signals, op)).await;
        if let Some(event) = loan.notification(result.as_ref().err()) {
            self.emit(host, event).await;
        }
        if let (Ok(Some(item)), Some(callback)) = (&result, &self.after) {
            invoke(&signals, callback(item)).await?;
        }
        result
    }

    async fn emit(&self, host: &Resources, event: CompactionEvent) {
        if let (Some(observer), Some(window)) = (&self.observe, host.requests.observer_window()) {
            let _ = tokio::time::timeout(window, observer(event)).await;
        }
    }

    async fn request(
        &self,
        host: &Resources,
        loan: &mut JournalLoan<'_>,
        (signals, op): (&mut Signals, Operation<'_>),
    ) -> Result<Option<Compacted>, Error> {
        let facts = (host.identity::<16>()?, host.clock.now(), op.trigger);
        let Some(trigger) = loan.select(&host.requests, facts, op.pinned)? else {
            return Ok(None);
        };
        let answer = match &self.before {
            Some(callback) => invoke(signals, callback(trigger)).await?,
            None => CompactionDecision::default(),
        };
        signals.check()?;
        let Some(prepared) = loan.resume(answer)? else {
            return Ok(None);
        };
        if let Some(event) = prepared.1.notification() {
            self.emit(host, event).await;
        }
        compact::drive(host, signals, op.timeout, prepared).await.map(Some)
    }
}

async fn invoke<T>(signals: &Signals, callback: Reply<T>) -> Result<T, Error> {
    tokio::select! {
        biased;
        error=signals.interrupted() => Err(error),
        answer=callback => answer,
    }
}
