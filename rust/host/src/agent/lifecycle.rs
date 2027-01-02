//! Keep every selected handler alive across interrupted reads, and wake when all of them have returned.
mod scope;
use super::{
    SessionBuilder,
    agent::{HookBatch, HookReply},
    callbacks::{Handlers, Task},
};
use crate::{Cancel, Error, Hook, HookInput, HookOutput, core::run_engine::Completion};
pub use scope::LifecycleScope;
use std::{
    future::{Future, poll_fn},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex},
    task::Poll,
};

type Callback = Box<dyn Fn(HookInput) -> Task<Result<HookOutput, Error>> + Send + Sync>;

#[derive(Default)]
pub(super) struct Lifecycle {
    attached: Option<LifecycleScope>,
    borrowed: Mutex<Option<Arc<scope::Replies>>>,
    owner: Option<scope::Owner>,
    entries: Vec<Arc<Registration>>,
    pending: Option<Inbox>,
}

impl super::Session {
    /// End the conversation and await its SessionEnd handlers. Repeated closes do nothing.
    pub async fn close(&mut self) -> Result<(), Error> {
        let pending = self.state.close()?;
        self.resources.handlers.end_generation(pending).await
    }

    /// End the current generation and start fresh with the same bindings. Rejected after close.
    pub async fn reset(&mut self) -> Result<(), Error> {
        let pending = self.state.reset(
            &mut self.resources.requests,
            self.resources.clock.now(),
            &super::clock::Entropy,
        )?;
        super::skills::attach(&self.state, &mut self.resources.tools);
        self.resources.handlers.end_generation(pending).await
    }
}

// Pending tasks belong to the old generation even if the caller drops the end future.
struct Retire<'a>(&'a Lifecycle);

impl Drop for Retire<'_> {
    fn drop(&mut self) {
        let detached = self.0.borrowed.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(detached);
        if self.0.owner.is_none()
            && let Some(queue) = &self.0.pending
        {
            let pending = std::mem::take(&mut *queue.0.lock().unwrap_or_else(|err| err.into_inner()));
            drop(pending);
        }
    }
}

impl Handlers {
    pub(super) async fn end_generation(
        &self,
        pending: Option<(HookBatch, super::agent::ending::Ending)>,
    ) -> Result<(), Error> {
        let _retire = Retire(&self.lifecycle);
        if let Some((batch, receipt)) = pending {
            receipt.complete(self.fire(batch, None)?.await)?;
        }

        Ok(())
    }
}

impl SessionBuilder {
    /// Receive Event::HookMessage with full identity instead of the default Event::HookSystemMessage text.
    pub fn hook_message_events(mut self, enabled: bool) -> Self {
        self.handlers.hook_message_events = enabled;
        self
    }

    /// Add one lifecycle handler. Matches run concurrently, and results are applied in registration order.
    /// No lifecycle callbacks run by default.
    pub fn lifecycle_hook<F, Fut>(mut self, hook: Hook, callback: F) -> Self
    where
        F: Fn(HookInput) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<HookOutput, Error>> + Send + 'static,
    {
        self.handlers.lifecycle.add(register(hook, callback));
        self
    }
}

pub(super) struct Scope(pub(super) Cancel);

impl Scope {
    fn finish<T>(self, outcome: Result<T, tokio::time::error::Elapsed>) -> Option<T> {
        if outcome.is_err() {
            self.0.cancel("lifecycle hook timed out");
        }
        outcome.ok()
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        self.0.cancel("lifecycle callback scope closed");
    }
}

pub(crate) fn compile_hook_regex(pattern: &str) -> Result<regress::Regex, String> {
    regress::Regex::from_unicode(pattern.encode_utf16().map(u32::from), regress::Flags::default())
        .map_err(|error| format!("Invalid regular expression: /{pattern}/: {error}"))
}

pub(super) struct Registration {
    hook: Hook,
    regex: Option<Result<regress::Regex, String>>,
    callback: Callback,
}

impl Lifecycle {
    fn get(&self, slot: usize) -> Result<&Registration, Error> {
        self.entries
            .get(slot)
            .map(Arc::as_ref)
            .ok_or_else(|| Error::host("unknown lifecycle hook"))
    }

    fn matches(&self, slot: usize, name: &str) -> Result<bool, Error> {
        let regex = self
            .get(slot)?
            .regex
            .as_ref()
            .and_then(|expr| expr.as_ref().ok())
            .ok_or_else(|| Error::host("missing hook expression"))?;
        let units: Vec<u16> = name.encode_utf16().collect();
        Ok(regex.find_from_ucs2(&units, 0).next().is_some())
    }
}

impl Handlers {
    pub(super) fn matches_any(&self, ids: &[u32], name: &str) -> Result<bool, Error> {
        for &id in ids {
            let slot = usize::try_from(id).map_err(|_| Error::host("unknown lifecycle hook"))?;
            if self.lifecycle.matches(slot, name)? {
                return Ok(true);
            }
        }
        Ok(ids.is_empty())
    }

    pub(super) fn tool_hooks(&self) -> bool {
        self.lifecycle.entries.iter().any(|entry| entry.hook.uses_tool_call())
    }
    pub(super) fn lifecycle_enabled(&self) -> bool {
        !self.lifecycle.entries.is_empty()
    }
    pub(super) fn registrations(&self) -> Result<Vec<Hook>, Error> {
        self.lifecycle
            .entries
            .iter()
            .map(|entry| {
                if let Some(Err(reason)) = &entry.regex {
                    return Err(Error::config(reason.clone()));
                }
                Ok(entry.hook.clone())
            })
            .collect()
    }

    pub(super) fn initial_hooks(&self, session: &mut super::agent::Session) -> Result<(), Error> {
        self.lifecycle.transferred(session)?;
        self.deliver_hooks(session)
    }

    pub(super) fn deliver_hooks(&self, session: &mut super::agent::Session) -> Result<(), Error> {
        if let Some(inbox) = &self.lifecycle.pending {
            session.submit_background(inbox.drain()?);
        }
        Ok(())
    }

    pub(super) fn has_background_hooks(&self) -> bool {
        self.lifecycle.pending.is_some()
    }
}

// A team shares the registrations on its template. The tasks and replies belong to a single session.
#[derive(Clone, Default)]
pub(super) struct Inbox(Arc<Mutex<Vec<Background>>>);

impl Inbox {
    pub(super) fn drain(&self) -> Result<Vec<HookReply>, Error> {
        let mut replies = Vec::new();
        let mut pending = self.0.lock().map_err(|_| Error::host("background hook queue"))?;
        for wave in pending.iter_mut() {
            wave.drain(&mut replies)?;
        }
        pending.retain(|wave| !wave.running.is_empty());
        drop(pending);
        replies.sort_by_key(|(when, _)| *when);
        Ok(replies.into_iter().map(|(_, reply)| reply).collect())
    }
}

impl Handlers {
    pub(super) fn fire(&self, mut batch: HookBatch, inbox: Option<&Inbox>) -> Result<Task<Completion>, Error> {
        let mut tasks = Vec::with_capacity(batch.calls.len());
        for mut call in batch.select(|slot, name| self.lifecycle.matches(slot, name))? {
            if let Some(owner) = &self.lifecycle.owner {
                call.input.conversation_id.clone_from(&owner.conversation_id);
                call.input.run_id = None;
            }
            let callback = &self.lifecycle.get(call.slot)?.callback;
            let scope = Scope(call.input.cancel.clone());
            let future = catch_unwind(AssertUnwindSafe(|| callback(call.input)));
            let task = tokio::time::timeout(call.timeout, guarded(future));
            let pending: Task<HookReply> = Box::pin(async move { call.ticket.resolve(scope.finish(task.await)) });
            tasks.push((call.background, Some(pending)));
        }
        let queue = inbox.or(self.lifecycle.pending.as_ref()).cloned();
        Ok(Box::pin(async move {
            let mut wave = Background::default();
            let receipts = wave.collect(tasks).await;
            if let Some(queue) = queue
                && (!wave.ready.is_empty() || !wave.running.is_empty())
            {
                queue.0.lock().unwrap_or_else(|err| err.into_inner()).push(wave);
            }
            batch.complete(receipts)
        }))
    }
}

type Answer = (std::time::Instant, HookReply);
type Waiting = (bool, Option<Task<HookReply>>);

/// Held locally until foreground settlement. Cancelling the wave drops all of its tasks.
#[derive(Default)]
struct Background {
    ready: Vec<Answer>,
    running: tokio::task::JoinSet<Answer>,
}

impl Background {
    fn drain(&mut self, replies: &mut Vec<Answer>) -> Result<(), Error> {
        replies.append(&mut self.ready);
        while let Some(answer) = self.running.try_join_next() {
            replies.push(answer.map_err(|error| Error::host(error.to_string()))?);
        }
        Ok(())
    }

    fn poll_wave(
        &mut self,
        cx: &mut std::task::Context<'_>,
        tasks: &mut [Waiting],
        completed: &mut Vec<HookReply>,
    ) -> Poll<()> {
        let mut result = Poll::Ready(());
        for (background, slot) in tasks {
            let Some(mut task) = slot.take() else { continue };
            match (task.as_mut().poll(cx), *background) {
                (Poll::Ready(reply), false) => completed.push(reply),
                (Poll::Ready(reply), true) => self.ready.push((std::time::Instant::now(), reply)),
                (Poll::Pending, false) => {
                    *slot = Some(task);
                    result = Poll::Pending;
                }
                (Poll::Pending, true) => {
                    self.running.spawn(timestamped(task));
                }
            }
        }
        result
    }

    async fn collect(&mut self, mut tasks: Vec<Waiting>) -> Vec<HookReply> {
        let mut completed = Vec::new();
        poll_fn(|cx| self.poll_wave(cx, &mut tasks, &mut completed)).await;
        completed
    }
}

// Guard the very first poll as well as later polls in the background task. A handler
// that unwinds must produce its own failed receipt, never a JoinError in the next turn.
async fn guarded(task: std::thread::Result<Task<Result<HookOutput, Error>>>) -> Result<HookOutput, Error> {
    let failed = |_| Error::host("lifecycle hook panicked");
    let mut task = task.map_err(failed)?;
    poll_fn(|cx| match catch_unwind(AssertUnwindSafe(|| task.as_mut().poll(cx))) {
        Ok(result) => result,
        Err(error) => Poll::Ready(Err(failed(error))),
    })
    .await
}

async fn timestamped(task: Task<HookReply>) -> Answer {
    let reply = task.await;
    (std::time::Instant::now(), reply)
}

fn register<F, Fut>(hook: Hook, callback: F) -> Arc<Registration>
where
    F: Fn(HookInput) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<HookOutput, Error>> + Send + 'static,
{
    Arc::new(Registration {
        regex: hook.pattern().map(compile_hook_regex),
        hook,
        callback: Box::new(move |input| Box::pin(callback(input))),
    })
}

impl Lifecycle {
    fn add(&mut self, entry: Arc<Registration>) {
        if entry.hook.is_background() {
            self.pending.get_or_insert_with(Default::default);
        }
        self.entries.push(entry);
    }
}

impl Handlers {
    pub(super) fn from_hooks(common: &[Arc<Registration>]) -> Self {
        let mut handlers = Self::default();
        for entry in common {
            handlers.lifecycle.add(entry.clone());
        }
        handlers
    }
}

impl super::AgentBuilder {
    /// Add an agent-wide handler, before session-local handlers. No handlers are installed by default.
    /// The callback is shared across conversations. Every session owns its own pending deliveries.
    pub fn lifecycle_hook<F, Fut>(mut self, hook: Hook, callback: F) -> Self
    where
        F: Fn(HookInput) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<HookOutput, Error>> + Send + 'static,
    {
        self.definition.lifecycle.push(hook.clone());
        self.hooks.push(register(hook, callback));
        self
    }
}

impl super::Session {
    /// Inspect the active turn hooks. The engine invokes this combination automatically when driving a run.
    pub fn combined_hooks(&self) -> crate::Callbacks {
        self.resources.handlers.profile()
    }

    /// Inspect agent and session lifecycle registrations together, in dispatch order.
    pub fn lifecycle_hooks(&self) -> impl Iterator<Item = &Hook> {
        self.resources
            .handlers
            .lifecycle
            .entries
            .iter()
            .map(|entry| &entry.hook)
    }
}
