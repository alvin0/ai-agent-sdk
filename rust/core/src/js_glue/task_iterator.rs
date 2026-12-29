mod length;
use length::batch_length;
mod cancel;
use cancel::Cancellation;
mod join;
use super::{
    Js, JsResult,
    agent::iterator_method,
    executor::{self, Running},
    promise::{self, Completion, Notification, Scope, promise},
    sync_policy::overlay,
};
use crate::io::bridge::BridgeTask;
use join::Join;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

type Requests<V> = Rc<RefCell<VecDeque<Completion<V>>>>;

struct Emission<V> {
    value: V,
    callback: V,
    id: V,
}

enum Pending<V> {
    One(Emission<V>),
    Batch {
        values: V,
        next: u32,
        length: u32,
        callback: V,
        id: V,
    },
}

pub(super) struct IteratorState<J: Js> {
    driver: RefCell<std::rc::Weak<Running<J>>>,
    js: J,
    cancellation: Cancellation<J::Value>,
    closed: Cell<bool>,
    terminal: RefCell<Option<Option<J::Value>>>,
    queue: RefCell<VecDeque<Pending<J::Value>>>,
    current: RefCell<Option<Emission<J::Value>>>,
    changed: Notification,
    pulls: promise::turns::Turns<J::Value>,
    end: J::Value,
    stopped: std::cell::OnceCell<J::Value>,
}

pub(super) fn open<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    iterate(js, args, None)
}

pub fn iterate_owned_task<J: Js>(js: J, args: &J::Value, task: BridgeTask) -> JsResult<J> {
    iterate(js, args, Some(task))
}

pub(super) fn iterate<J: Js>(js: J, args: &J::Value, owned: Option<BridgeTask>) -> JsResult<J> {
    let options = js.get(args, "2")?;
    let caller = js.get(&options, "signal")?;
    let consumer_reason = js.get(&options, "consumerReturnReason")?;
    let controller = js.new_instance("AbortController", &[])?;
    run(
        js,
        (caller, consumer_reason),
        Cancellation::Host(controller.clone()),
        |state| launch(js, (args, options), (state, controller), owned),
    )
}

pub(super) fn provider<J: Js>(
    js: J,
    [caller, label, redirect]: [J::Value; 3],
    task: BridgeTask,
    port: super::provider::Operation<J>,
) -> JsResult<J> {
    let signal = Rc::new(RefCell::new(None));
    run(
        js,
        (caller, label),
        Cancellation::Private(Rc::clone(&signal)),
        |state| {
            let driver = executor::prepare_provider(js, (task, port), (state, signal), redirect)?;
            state.driver.replace(Rc::downgrade(&driver));
            Ok(driver)
        },
    )
}

fn run<J: Js>(
    js: J,
    (caller, consumer_reason): (J::Value, J::Value),
    cancellation: Cancellation<J::Value>,
    launch: impl FnOnce(&Rc<IteratorState<J>>) -> JsResult<J, Rc<Running<J>>>,
) -> JsResult<J> {
    let state = Rc::new(IteratorState {
        driver: RefCell::default(),
        js,
        cancellation,
        closed: Cell::default(),
        terminal: RefCell::default(),
        queue: RefCell::default(),
        current: RefCell::default(),
        changed: Notification::default(),
        pulls: promise::turns::Turns::new(),
        stopped: Default::default(),
        end: item(js, js.undefined(), true)?,
    });
    let target = Rc::downgrade(&state);
    let source = caller.clone();
    let (forward, listener) = js.scoped_function(move |_| match target.upgrade() {
        Some(target) => target.cancel(js.get_static(&source, "reason")?),
        None => Ok(js.undefined()),
    })?;
    js.listen(&caller, &forward)?;
    if js.truthy(&js.opt_get(&caller, "aborted")?) {
        js.invoke(&forward, &js.undefined(), &[])?;
    }
    let pending = launch(&state);
    let receiver = Rc::clone(&state);
    let running = Rc::new(Join::new());
    let finished = Rc::clone(&running);
    promise::start(
        js,
        |scope| async move {
            let result = match pending {
                Ok(task) => task.run(scope).await,
                Err(error) => Err(error),
            };
            let terminal = result.err().map(|error| js.caught(error)).transpose();
            let result = terminal.and_then(|reason| receiver.finish(reason));
            let cleanup = js.unlisten(&caller, &forward);
            drop(listener);
            result?;
            cleanup?;
            Ok(js.undefined())
        },
        move |result| finished.finish(js, result),
    );
    methods(js, state, running, consumer_reason)
}

fn launch<J: Js>(
    js: J,
    (args, options): (&J::Value, J::Value),
    (state, controller): (&Rc<IteratorState<J>>, J::Value),
    owned: Option<BridgeTask>,
) -> JsResult<J, Rc<Running<J>>> {
    let run_options = overlay(js, options)?;
    let weak = Rc::downgrade(state);
    let one = js.function(move |[value, callback, id]| {
        if let Some(state) = weak.upgrade() {
            state
                .queue
                .borrow_mut()
                .push_back(Pending::One(Emission { value, callback, id }));
            state.changed.notify();
        }
        Ok(js.undefined())
    })?;
    let weak = Rc::downgrade(state);
    let many = js.function(move |[values, callback, id]| {
        if let Some(state) = weak.upgrade() {
            let length = js.get_static(&values, "length")?;
            if let Some(length) = batch_length(js, &length) {
                state.queue.borrow_mut().push_back(Pending::Batch {
                    values,
                    next: 0,
                    length,
                    callback,
                    id,
                });
            }
            state.changed.notify();
        }
        Ok(js.undefined())
    })?;
    js.set(&run_options, "signal", &js.get(&controller, "signal")?)?;
    js.set(&run_options, "onEmitOne", &one)?;
    js.set(&run_options, "onEmitMany", &many)?;
    executor::prepare(
        js,
        js.array(&[
            js.get(args, "0")?,
            js.get(args, "1")?,
            run_options,
            js.get(args, "3")?,
            js.get(args, "4")?,
            js.get(args, "5")?,
        ])?,
        owned,
    )
}

fn methods<J: Js>(
    js: J,
    state: Rc<IteratorState<J>>,
    running: Rc<Join<J::Value>>,
    consumer_reason: J::Value,
) -> JsResult<J> {
    let result = js.object()?;
    if let Some(driver) = state.driver.borrow().upgrade() {
        driver.bind_stream(&result)?;
    }
    let identity = super::session::bound(js, &result, "valueOf", &[])?;
    iterator_method(js, &result, identity)?;
    // Queue even reentrant pulls from an acknowledgement or then getter.
    let requests = Rc::new(RefCell::new(VecDeque::new()));
    let active = Rc::new(Cell::new(false));
    // A single owner per cursor. Bind only the action so detached methods
    // retain both cancellation and queued-demand state.
    let dispatch = js.function(move |[action, value, _]| {
        if !js.is_undefined(&action) {
            let state = Rc::clone(&state);
            let running = Rc::clone(&running);
            let (name, reason) = if js.truthy(&action) {
                ("return", state.return_reason(&consumer_reason)?)
            } else {
                ("throw", value.clone())
            };
            return promise(js, |scope| async move {
                state.close(&scope, running, (name, reason, value)).await
            });
        }
        let (result, request) = Completion::open(js)?;
        requests.borrow_mut().push_back(request);
        if !active.replace(true) {
            let active = Rc::clone(&active);
            let reader = Rc::clone(&state);
            let requests = Rc::clone(&requests);
            promise::start(js, |scope| reader.drain(scope, requests), move |_| active.set(false));
        }
        Ok(result)
    })?;
    for (name, action) in [
        ("next", js.undefined()),
        ("return", js.boolean(true)),
        ("throw", js.boolean(false)),
    ] {
        let method = js.bind_private(&dispatch, &[js.undefined(), action])?;
        js.set_static(&result, name, &method)?;
    }
    Ok(result)
}

impl<J: Js> IteratorState<J> {
    async fn drain(self: Rc<Self>, scope: Scope<J>, requests: Requests<J::Value>) -> JsResult<J> {
        loop {
            let request = requests.borrow_mut().pop_front();
            let Some(request) = request else { break };
            // The caller may abort synchronously after next(). Leave the
            // buffered emission unclaimed until that turn has completed.
            let result = match self.pulls.checkpoint(&scope).await {
                Ok(()) => self.pull(&scope).await,
                Err(error) => Err(error),
            };
            request.finish(self.js, result);
        }
        Ok(self.js.undefined())
    }

    pub(super) fn private_http(&self) -> bool {
        matches!(self.cancellation, Cancellation::Private(_))
    }
    pub(super) fn emit(&self, rows: Vec<J::Value>, id: u32) {
        let count = rows.len();
        let js = self.js;
        let mut queue = self.queue.borrow_mut();
        for (index, value) in rows.into_iter().enumerate() {
            let id = if index + 1 == count {
                js.number(f64::from(id))
            } else {
                js.undefined()
            };
            queue.push_back(Pending::One(Emission {
                value,
                id,
                callback: js.undefined(),
            }));
        }
        drop(queue);
        self.changed.notify();
    }
    fn acknowledge(&self, emission: Emission<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        if !js.nullish(&emission.callback) {
            js.invoke(&emission.callback, &js.undefined(), &[emission.id])?;
        } else if !js.is_undefined(&emission.id)
            && let Some(driver) = self.driver.borrow().upgrade()
        {
            driver.acknowledge(emission.id)?;
        }
        Ok(())
    }

    pub(super) fn transfer(&self) -> JsResult<J, Option<u32>> {
        let Some(current) = self.current.borrow().as_ref().map(|item| item.id.clone()) else {
            return Ok(None);
        };
        if self.js.is_undefined(&current) {
            return Ok(None);
        }
        let id = super::executor_codec::effect_id(self.js, &current)?;
        self.current.take();
        Ok(Some(id))
    }

    fn acknowledge_current(&self) -> JsResult<J, ()> {
        if let Some(current) = self.current.take() {
            self.acknowledge(current)?;
        }
        Ok(())
    }

    fn finish(&self, reason: Option<J::Value>) -> JsResult<J, ()> {
        self.terminal.replace(Some(reason));
        self.acknowledge_current()?;
        let queue = self.queue.take();
        for pending in queue {
            let item = match pending {
                Pending::One(item) => item,
                Pending::Batch { id, callback, .. } => Emission {
                    value: self.js.undefined(),
                    id,
                    callback,
                },
            };
            self.acknowledge(item)?;
        }
        self.changed.notify();
        Ok(())
    }

    async fn pull(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        if self.closed.get() {
            return Ok(self.end.clone());
        }
        self.acknowledge_current()?;
        loop {
            self.changed.reset();
            if self.closed.get() {
                return Ok(self.end.clone());
            }
            if let Some(terminal) = self.terminal.take() {
                self.closed.set(true);
                return terminal.map_or_else(|| Ok(self.end.clone()), |reason| Err(js.throw(reason)));
            }
            if !self.cancelled()?
                && let Some(emission) = self.pop()?
            {
                let value = item(js, emission.value.clone(), false)?;
                self.current.replace(Some(emission));
                return Ok(value);
            }
            self.changed.wait(scope).await;
        }
    }
    fn pop(&self) -> JsResult<J, Option<Emission<J::Value>>> {
        let js = self.js;
        let pending = self.queue.borrow_mut().pop_front();
        let Some(pending) = pending else { return Ok(None) };
        match pending {
            Pending::One(item) => Ok(Some(item)),
            Pending::Batch {
                values,
                next,
                length,
                callback,
                id,
            } => {
                let offset = next + 1;
                let value = js.get(&values, &next.to_string())?;
                if offset == length {
                    return Ok(Some(Emission { value, callback, id }));
                }
                self.queue.borrow_mut().push_front(Pending::Batch {
                    values,
                    next: offset,
                    length,
                    callback,
                    id: id.clone(),
                });
                Ok(Some(Emission {
                    value,
                    callback: js.undefined(),
                    id,
                }))
            }
        }
    }
}

fn item<J: Js>(js: J, value: J::Value, done: bool) -> JsResult<J> {
    js.record(&[("done", js.boolean(done)), ("value", value)])
}
