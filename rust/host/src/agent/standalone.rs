//! Foreground summaries over caller-owned journals.
use super::{RequestTemplate, Resources, Session, SessionBuilder, cancellation::Signals, compact};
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
    catalog: crate::core::run_engine::agent::CompactionCatalog,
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

    /// Supply fresh request settings for a single manual or automatic attempt.
    /// Settings are discarded on success, failure or cancellation.
    pub fn request(&mut self, options: crate::CompactionOptions) -> Result<CompactionRequest<'_>, Error> {
        let template = self.session.resources.requests.for_compaction(options)?;
        Ok(CompactionRequest {
            template: Some(template),
            ..self.original()
        })
    }

    fn original(&mut self) -> CompactionRequest<'_> {
        CompactionRequest {
            state: &mut self.session.state,
            host: &self.session.resources,
            hooks: &mut self.hooks,
            template: None,
        }
    }

    /// Check pressure using the session defaults. No provider call without a known limit.
    pub async fn before_step(&mut self, history: &mut History, step: CompactionStep) -> Result<(), Error> {
        self.original().before_step(history, step).await
    }

    /// Attempt recovery with the original request settings. False means no retry.
    pub async fn on_request_error(
        &mut self,
        history: &mut History,
        step: CompactionStep,
        error: &Error,
    ) -> Result<bool, Error> {
        self.original().on_request_error(history, step, error).await
    }

    /// Compact an eligible prefix with the original settings. Pass an empty slice for no pins.
    pub async fn compact_now(
        &mut self,
        history: &mut History,
        pinned: &[Arc<Message>],
        timeout: Duration,
    ) -> Result<Option<Compacted>, Error> {
        self.original().compact_now(history, pinned, timeout).await
    }
}

/// One operation borrowing its compactor exclusively. Dropping it preserves the original settings.
pub struct CompactionRequest<'a> {
    state: &'a mut crate::core::run_engine::agent::Session,
    host: &'a Resources,
    hooks: &'a mut Hooks,
    template: Option<RequestTemplate>,
}

impl CompactionRequest<'_> {
    /// Check pressure before a work step. With no known input limit this sends no request.
    pub async fn before_step(self, history: &mut History, step: CompactionStep) -> Result<(), Error> {
        self.automatic(history, step, None).await.map(|_| ())
    }

    /// Return true to retry a context overflow after a successful checkpoint.
    /// Other failures, pre-cancelled steps and exhausted retry limits return false.
    pub async fn on_request_error(
        self,
        history: &mut History,
        step: CompactionStep,
        error: &Error,
    ) -> Result<bool, Error> {
        self.automatic(history, step, Some(error)).await
    }

    async fn automatic(
        self,
        history: &mut History,
        step: CompactionStep,
        error: Option<&Error>,
    ) -> Result<bool, Error> {
        let host = self.host;
        let mut loan = self.state.borrow_journal(history)?;
        let mut action = loan.maintain(&step, error);
        while let CompactionAction::Compact(trigger) = action {
            let result = tokio::select! {
                biased;
                reason=step.cancel.cancelled()=>Err(Error::Cancelled { reason: reason.into() }),
                result=self.hooks.perform(host,&mut loan,Operation {
                    template:self.template.as_ref(),trigger,pinned:&step.pinned_messages,timeout:step.timeout,
                })=>result,
            };
            action = loan.advance(result, &step.cancel)?;
        }
        Ok(action == CompactionAction::RetryRequest)
    }

    /// Compact an eligible prefix without a pressure check. Pass an empty slice for no pins.
    /// The deadline covers both callbacks and the provider. Dropping the future returns the journal.
    pub async fn compact_now(
        self,
        history: &mut History,
        pinned: &[Arc<Message>],
        timeout: Duration,
    ) -> Result<Option<Compacted>, Error> {
        let mut loan = self.state.borrow_journal(history)?;
        let op = Operation {
            template: self.template.as_ref(),
            trigger: CompactionTrigger::Manual,
            pinned,
            timeout,
        };
        self.hooks.perform(self.host, &mut loan, op).await
    }
}

struct Operation<'a> {
    template: Option<&'a RequestTemplate>,
    trigger: CompactionTrigger,
    pinned: &'a [Arc<Message>],
    timeout: Duration,
}

impl Hooks {
    async fn perform(
        &mut self,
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
        &mut self,
        host: &Resources,
        loan: &mut JournalLoan<'_>,
        (signals, op): (&mut Signals, Operation<'_>),
    ) -> Result<Option<Compacted>, Error> {
        let template = op.template.unwrap_or(&host.requests);
        let scope = Discovery(crate::Cancel::new());
        let lookup = loan.discover(template, &mut self.catalog, |provider, id| {
            let Some(client) = host.providers.resolve(&provider) else {
                let error = Error::config(format!("unknown provider {provider}"));
                return Box::pin(std::future::ready(Err(error)));
            };
            client.resolve_model(provider, id, scope.0.clone())
        });
        tokio::select! {
            biased;
            error = signals.interrupted() => return Err(host.requests.summary_interruption(error, Some(op.timeout))),
            () = lookup => {}
        }
        let facts = (host.identity::<16>()?, host.clock.now(), op.trigger);
        let Some(trigger) = loan.select(template, facts, op.pinned)? else {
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

struct Discovery(crate::Cancel);

impl Drop for Discovery {
    fn drop(&mut self) {
        self.0.cancel("compaction lookup ended");
    }
}

async fn invoke<T>(signals: &Signals, callback: Reply<T>) -> Result<T, Error> {
    tokio::select! {
        biased;
        error=signals.interrupted() => Err(error),
        answer=callback => answer,
    }
}
