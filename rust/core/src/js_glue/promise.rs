mod channel;
pub(super) use channel::Channel;
mod deadline;
mod race;
pub(super) use race::{race_abort, race_abort_discard};
pub(super) mod turns;

use super::{Js, JsResult};
use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    pin::Pin,
    rc::{Rc, Weak},
    task::{Context, Poll, Waker},
};

pub(super) struct Deferred<J: Js> {
    pub promise: J::Value,
    pub resolve: J::Value,
    pub reject: J::Value,
}

impl<J: Js> Deferred<J> {
    pub fn new(js: J) -> JsResult<J, Self> {
        let constructor = js.global_value("Promise")?;
        let with_resolvers = js.get_static(&constructor, "withResolvers")?;
        if js.type_of(&with_resolvers) == super::Type::Function {
            let record = js.invoke(&with_resolvers, &constructor, &[])?;
            return Ok(Self {
                promise: js.get_static(&record, "promise")?,
                resolve: js.get_static(&record, "resolve")?,
                reject: js.get_static(&record, "reject")?,
            });
        }
        Self::construct(js, &constructor)
    }

    fn construct(js: J, constructor: &J::Value) -> JsResult<J, Self> {
        let settlers = Rc::new(RefCell::new(None));
        let store = Rc::clone(&settlers);
        let executor = js.function(move |[resolve, reject, _]| {
            store.replace(Some((resolve, reject)));
            Ok(js.undefined())
        })?;
        let promise = js.construct(constructor, &[executor])?;
        let (resolve, reject) = settlers
            .take()
            .ok_or_else(|| js.error("TypeError", "Promise constructor did not provide settling functions"))?;
        Ok(Self {
            promise,
            resolve,
            reject,
        })
    }
}

/// An internal request has exactly one consumer. Keep the native resolver
/// record together across suspension, only touching the selected reaction.
/// Public races still expose individual settlers through Deferred.
pub(super) enum Completion<V> {
    Native(Box<dyn FnOnce(bool, V)>),
    Record(V),
    Pair(V, V),
}

impl<V> Completion<V> {
    pub fn open<J: Js<Value = V>>(js: J) -> JsResult<J, (V, Self)> {
        if let Some((promise, settle)) = js.pending()? {
            return Ok((promise, Self::Native(settle)));
        }
        let constructor = js.global_value("Promise")?;
        let method = js.get_object_static(&constructor, "withResolvers")?;
        if js.type_of(&method) == super::Type::Function {
            let record = js.invoke(&method, &constructor, &[])?;
            return Ok((js.get_object_static(&record, "promise")?, Self::Record(record)));
        }
        let Deferred {
            promise,
            resolve,
            reject,
        } = Deferred::construct(js, &constructor)?;
        Ok((promise, Self::Pair(resolve, reject)))
    }

    pub fn finish<J: Js<Value = V>>(self, js: J, result: JsResult<J>) {
        match self {
            Self::Native(settle) => match result {
                Ok(value) => settle(false, value),
                Err(error) => {
                    if let Ok(value) = js.caught(error) {
                        settle(true, value);
                    }
                }
            },
            Self::Record(record) => {
                let (name, value) = match result {
                    Ok(value) => ("resolve", value),
                    Err(error) => match js.caught(error) {
                        Ok(value) => ("reject", value),
                        Err(_) => return,
                    },
                };
                if let Ok(method) = js.get_object_static(&record, name) {
                    let _ = js.invoke(&method, &js.undefined(), &[value]);
                }
            }
            Self::Pair(resolve, reject) => settle(js, &resolve, &reject, result),
        }
    }
}

type LocalFuture = Pin<Box<dyn Future<Output = ()>>>;

#[derive(Default)]
struct Job {
    future: RefCell<Option<LocalFuture>>,
    polling: Cell<bool>,
    rerun: Cell<bool>,
}

impl Job {
    fn poll(&self) {
        if self.polling.replace(true) {
            self.rerun.set(true);
            return;
        }
        while let Some(mut future) = self.future.take() {
            self.rerun.set(false);
            if future.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready() {
                break;
            }
            self.future.replace(Some(future));
            if !self.rerun.get() {
                break;
            }
        }
        self.polling.set(false);
    }
}

pub(super) struct Scope<J: Js> {
    js: J,
    job: Weak<Job>,
    pub(super) channel: Option<Rc<Channel<J>>>,
}

impl<J: Js> Scope<J> {
    pub async fn checkpoint(&self) -> JsResult<J, ()> {
        let js = self.js;
        let ready = Rc::new(Cell::new(false));
        let completed = Rc::clone(&ready);
        let pending = Cell::new(self.job.upgrade());
        let resume = js.function(move |_| {
            completed.set(true);
            if let Some(job) = pending.take() {
                job.poll();
            }
            Ok(js.undefined())
        })?;
        js.microtask(&resume)?;
        drop(resume);
        poll_fn(|_| if ready.get() { Poll::Ready(()) } else { Poll::Pending }).await;
        Ok(())
    }

    /// Carry the suspended frame as a JS bound argument. Only the reaction owns
    /// that edge while pending, so an unreachable promise/run cycle is collectible.
    pub async fn wait_bound(&self, value: J::Value, frame: J::Value) -> JsResult<J, (J::Value, J::Value)> {
        let reply = Rc::new(RefCell::new(None));
        self.bind_frame(value, frame, Rc::clone(&reply))?;
        poll_fn(|_| reply.take().map_or(Poll::Pending, Poll::Ready)).await
    }
    fn bind_frame(&self, value: J::Value, frame: J::Value, reply: FrameReply<J>) -> JsResult<J, ()> {
        let js = self.js;
        let job = self
            .job
            .upgrade()
            .ok_or_else(|| js.error("Error", "No JavaScript job to resume"))?;
        let pending = Rc::new(Cell::new(Some((job, reply))));
        let success = Rc::clone(&pending);
        let resolve = js.function(move |[owner, value, _]| {
            if let Some((job, reply)) = success.take() {
                reply.replace(Some(Ok((owner, value))));
                job.poll();
            }
            Ok(js.undefined())
        })?;
        let fulfilled = js.call_static(&resolve, "bind", &[js.undefined(), frame])?;
        let rejected = js.function(move |[reason, ..]| {
            if let Some((job, reply)) = pending.take() {
                reply.replace(Some(Err(js.throw(reason))));
                job.poll();
            }
            Ok(js.undefined())
        })?;
        js.observe_promise(value, [fulfilled, rejected])
    }

    // JavaScript reactions resume this local future on its owning thread.
    // Drop the awaited handle before suspending so it can be collected.
    pub async fn wait_result(&self, value: JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let job = self
            .job
            .upgrade()
            .ok_or_else(|| js.error("Error", "No JavaScript job to resume"))?;
        let (value, rejected) = match value {
            Ok(value) => (value, false),
            Err(error) => (js.caught(error)?, true),
        };
        if let Some(channel) = &self.channel {
            return channel.wait(js, job, (value, rejected)).await;
        }
        let reply = Rc::new(RefCell::new(None));
        // Either reaction consumes the single continuation, releasing the job
        // even if the platform keeps the other callback alive until GC.
        let pending = Rc::new(RefCell::new(Some((job, Rc::clone(&reply)))));
        let reactions = reaction(js, pending)?;
        if rejected {
            let constructor = js.global_value("Promise")?;
            let promise = js.call_static(&constructor, "reject", &[value])?;
            js.call_static(&promise, "then", &reactions)?;
        } else {
            js.observe_promise(value, reactions)?;
        }
        poll_fn(|_| reply.take().map_or(Poll::Pending, Poll::Ready)).await
    }
}

type FrameReply<J> = Rc<RefCell<Option<JsResult<J, (<J as Js>::Value, <J as Js>::Value)>>>>;
type Reply<J> = Rc<RefCell<Option<JsResult<J>>>>;

// No discriminator crosses JS. Each branch takes the same one-shot slot,
// releasing the other branch's job even if a host keeps that callback.
type Continuation<J> = Rc<RefCell<Option<(Rc<Job>, Reply<J>)>>>;
fn reaction<J: Js>(js: J, pending: Continuation<J>) -> JsResult<J, [J::Value; 2]> {
    let branch = |failed: bool| {
        let pending = Rc::clone(&pending);
        js.function(move |[value, _, _]| {
            let Some((job, reply)) = pending.take() else {
                return Ok(js.undefined());
            };
            reply.replace(Some(if failed { Err(js.throw(value)) } else { Ok(value) }));
            js.prefer_named_properties();
            job.poll();
            Ok(js.undefined())
        })
    };
    Ok([branch(false)?, branch(true)?])
}

pub(super) fn start<J, F, Fut>(js: J, run: F, finish: impl FnOnce(JsResult<J>) + 'static)
where
    J: Js,
    F: FnOnce(Scope<J>) -> Fut,
    Fut: Future<Output = JsResult<J>> + 'static,
{
    let job = Rc::new(Job::default());
    let future = run(Scope {
        js,
        job: Rc::downgrade(&job),
        channel: None,
    });
    job.future.replace(Some(Box::pin(async move { finish(future.await) })));
    job.poll();
}

pub(super) fn promise<J, F, Fut>(js: J, run: F) -> JsResult<J>
where
    J: Js,
    F: FnOnce(Scope<J>) -> Fut,
    Fut: Future<Output = JsResult<J>> + 'static,
{
    let (promise, completion) = Completion::open(js)?;
    start(js, run, move |result| completion.finish(js, result));
    Ok(promise)
}

pub(super) fn adopt<J: Js>(js: J, run: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    js.adopt_result(run)
}

pub(super) fn settle<J: Js>(js: J, resolve: &J::Value, reject: &J::Value, result: JsResult<J>) {
    match result {
        Ok(value) => {
            let _ = js.invoke(resolve, &js.undefined(), &[value]);
        }
        Err(error) => {
            if let Ok(value) = js.caught(error) {
                let _ = js.invoke(reject, &js.undefined(), &[value]);
            }
        }
    }
}

// Multi-effect tasks commit sibling completions together after pending
// cancellation reactions. Reuse a single microtask callback per driver.
pub(super) struct CompletionBatch<J: Js> {
    turns: turns::Turns<J::Value>,
    js: J,
    ready: Cell<bool>,
    waiter: Rc<RefCell<Option<Rc<Job>>>>,
    run: J::Value,
}

impl<J: Js> CompletionBatch<J> {
    pub async fn checkpoint(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        self.turns.checkpoint(scope).await
    }
    pub fn new(js: J) -> JsResult<J, Self> {
        let waiter = Rc::new(RefCell::new(None::<Rc<Job>>));
        let weak = Rc::downgrade(&waiter);
        let run = js.function(move |_| {
            if let Some(job) = weak.upgrade().and_then(|waiter| waiter.take()) {
                job.poll();
            }
            Ok(js.undefined())
        })?;
        Ok(Self {
            js,
            ready: Cell::new(false),
            turns: turns::Turns::new(),
            waiter,
            run,
        })
    }

    pub fn reset(&self) {
        self.ready.set(false);
    }

    pub fn notify(&self) -> JsResult<J, ()> {
        if !self.ready.replace(true) && self.waiter.borrow().is_some() {
            self.js.microtask(&self.run)?;
        }
        Ok(())
    }

    pub async fn wait(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        self.waiter.replace(scope.job.upgrade());
        if self.ready.get()
            && let Err(error) = self.js.microtask(&self.run)
        {
            self.waiter.take();
            return Err(error);
        }
        poll_fn(|_| {
            if self.waiter.borrow().is_none() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
        Ok(())
    }
}

// A signal between two local Rust tasks never needs a JS promise.
#[derive(Default)]
pub(super) struct Notification {
    ready: Cell<bool>,
    waiter: RefCell<Option<Rc<Job>>>,
}

impl Notification {
    pub fn reset(&self) {
        self.ready.set(false);
    }

    // Only Rust jobs use this latch. Take the waiter before resuming it:
    // the next poll can arm the same latch or signal its producer again.
    pub fn notify(&self) {
        self.ready.set(true);
        let waiter = self.waiter.take();
        if let Some(job) = waiter {
            job.poll();
        }
    }

    pub async fn wait<J: Js>(&self, scope: &Scope<J>) {
        poll_fn(|_| {
            if self.ready.get() {
                Poll::Ready(())
            } else {
                self.waiter.replace(scope.job.upgrade());
                Poll::Pending
            }
        })
        .await;
    }
}
