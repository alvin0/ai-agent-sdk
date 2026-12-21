mod effects;
mod source;

use super::{Js, JsResult, delegate, promise};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
};

pub(super) fn open<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let options = js.get_static(args, "0")?;
    let plan = js.get_static(args, "1")?;
    // Private capability request from the retry decorator. Failover always
    // supplies a plan and owns its own iterator.
    if js.is_undefined(&plan) {
        return js.get_static(args, "3");
    }
    let adapter = js.object()?;
    js.spread(&adapter, js.get_static(args, "2")?)?;
    js.set(&adapter, "signal", &js.get_static(&options, "signal")?)?;
    let hooks = js.get_static(args, "3")?;
    delegate::observed_producer(js, &hooks.clone(), move |_| {
        Box::pin(async move {
            let state = State::new(js, adapter, hooks, None)?;
            Run::open(state, plan).map(delegate::Opened::Producer)
        })
    })
}

pub(super) struct RetryDispatch<J: Js> {
    pub owner: Rc<super::retry_adapter::Retry<J>>,
    pub target: J::Value,
    pub request: J::Value,
    pub context: J::Value,
    pub policy: J::Value,
    pub random: J::Value,
}

pub(super) fn retry<J: Js>(
    js: J,
    hooks: J::Value,
    [plan, teardown]: [J::Value; 2],
    retry: RetryDispatch<J>,
) -> JsResult<J, Rc<dyn delegate::Producer<J>>> {
    let adapter = js.record_static(&[
        ("teardownTimeoutMs", teardown),
        ("signal", js.get_static(&retry.request, "signal")?),
    ])?;
    Run::open(State::new(js, adapter, hooks, Some(retry))?, plan)
}

struct State<J: Js> {
    retry: Option<RetryDispatch<J>>,
    js: J,
    adapter: J::Value,
    hooks: J::Value,
    next_id: Cell<u32>,
    source: RefCell<Option<J::Value>>,
    chunks: RefCell<HashMap<u32, J::Value>>,
    failures: RefCell<HashMap<u32, J::Value>>,
    block_ids: J::Value,
    thrown: RefCell<Option<J::Value>>,
}

impl<J: Js> State<J> {
    fn new(js: J, adapter: J::Value, hooks: J::Value, retry: Option<RetryDispatch<J>>) -> JsResult<J, Rc<Self>> {
        let state = Rc::new(State {
            js,
            adapter,
            hooks,
            retry,
            next_id: Cell::default(),
            source: RefCell::default(),
            chunks: RefCell::default(),
            failures: RefCell::default(),
            block_ids: js.new_instance("Map", &[])?,
            thrown: RefCell::default(),
        });
        Ok(state)
    }

    fn id(&self, value: &J::Value) -> JsResult<J, u32> {
        self.js
            .numeric(value)
            .filter(|num| (0.0..=f64::from(u32::MAX)).contains(num) && num.fract() == 0.0)
            .map(id_number)
            .ok_or_else(|| self.js.error("TypeError", "Invalid model stream reference"))
    }

    fn allocate(&self) -> JsResult<J, u32> {
        let id = self.next_id.get();
        self.next_id.set(
            id.checked_add(1)
                .ok_or_else(|| self.js.error("RangeError", "Model stream reference overflow"))?,
        );
        Ok(id)
    }

    fn take_chunk(&self, id: u32) -> J::Value {
        self.chunks
            .borrow_mut()
            .remove(&id)
            .unwrap_or_else(|| self.js.undefined())
    }

    fn get_failure(&self, id: &J::Value, remove: bool) -> JsResult<J> {
        let js = self.js;
        if js.nullish(id) {
            return Ok(js.undefined());
        }
        let id = self.id(id)?;
        let item = if remove {
            self.failures.borrow_mut().remove(&id)
        } else {
            self.failures.borrow().get(&id).cloned()
        };
        Ok(item.unwrap_or_else(|| js.undefined()))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Validated u32 index"
)]
fn id_number(number: f64) -> u32 {
    number as u32
}

struct Forward<J: Js> {
    ids: VecDeque<u32>,
    member: J::Value,
    transform: J::Value,
}

struct Run<J: Js> {
    state: Rc<State<J>>,
    task: effects::Stream<J>,
    forward: RefCell<Option<Forward<J>>>,
    done: Cell<bool>,
}

impl<J: Js> Run<J> {
    fn open(state: Rc<State<J>>, plan: J::Value) -> JsResult<J, Rc<dyn delegate::Producer<J>>> {
        let task = state.task(plan)?;
        Ok(Rc::new(Self {
            state,
            task,
            forward: RefCell::default(),
            done: Cell::default(),
        }))
    }

    async fn advance(&self, scope: &promise::Scope<J>) -> JsResult<J> {
        let js = self.state.js;
        match self.next(scope).await {
            Ok(Some(value)) => item(js, value, false),
            Ok(None) => item(js, js.undefined(), true),
            Err(error) => {
                self.finish(scope, true).await?;
                Err(error)
            }
        }
    }

    async fn forward_next(&self, scope: &promise::Scope<J>) -> JsResult<J, Option<J::Value>> {
        let js = self.state.js;
        let Some(mut forward) = self.forward.take() else {
            return Ok(None);
        };
        let chunk = match forward.ids.pop_front() {
            Some(id) => Some(self.state.take_chunk(id)),
            None => self.state.pull(scope).await?,
        };
        let Some(chunk) = chunk else { return Ok(None) };
        let result = if js.truthy(&forward.transform) {
            js.invoke(&forward.transform, &js.undefined(), &[chunk, forward.member.clone()])?
        } else {
            chunk
        };
        self.forward.replace(Some(forward));
        Ok(Some(scope.wait_result(Ok(result)).await?))
    }

    async fn next(&self, scope: &promise::Scope<J>) -> JsResult<J, Option<J::Value>> {
        let js = self.state.js;
        while !self.done.get() {
            if let Some(value) = self.forward_next(scope).await? {
                return Ok(Some(value));
            }
            let Some(event) = self.task.next(&self.state, scope).await? else {
                self.finish(scope, false).await?;
                return Ok(None);
            };
            match event.get("kind").and_then(serde_json::Value::as_str) {
                Some("progress") => {
                    let id = self.chunk_id(event.get("id").unwrap_or(&serde_json::Value::Null))?;
                    return Ok(Some(scope.wait_result(Ok(self.state.take_chunk(id))).await?));
                }
                Some("forward") => self.forward.replace(Some(self.forwarding(&event)?)),
                Some("terminal") => return self.terminal(&super::leaf_effect::decode(js, &event)?).map(Some),
                _ => None,
            };
        }
        Ok(None)
    }

    fn chunk_id(&self, id: &serde_json::Value) -> JsResult<J, u32> {
        id.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| self.state.js.error("TypeError", "Invalid model stream reference"))
    }

    fn forwarding(&self, event: &serde_json::Value) -> JsResult<J, Forward<J>> {
        let js = self.state.js;
        let transform = if self.state.retry.is_some() {
            js.undefined()
        } else {
            js.get_static(&self.state.adapter, "transform")?
        };
        let ids = event
            .get("ids")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .map(|id| self.chunk_id(id))
            .collect::<JsResult<J, _>>()?;
        let member = match event.get("member") {
            Some(value) => super::leaf_effect::decode(js, value)?,
            None => js.undefined(),
        };
        Ok(Forward { ids, transform, member })
    }

    fn terminal(&self, event: &J::Value) -> JsResult<J> {
        let js = self.state.js;
        let failure = js.get_static(event, "failure")?;
        let failure = if js.nullish(&failure) {
            self.state.get_failure(&js.get_static(event, "id")?, false)?
        } else {
            failure
        };
        js.record(&[
            ("type", js.string("finish")),
            (
                "reason",
                js.record(&[("kind", js.get_static(event, "reason")?), ("failure", failure)])?,
            ),
        ])
    }

    async fn finish(&self, scope: &promise::Scope<J>, _cancel: bool) -> JsResult<J, ()> {
        if self.done.replace(true) {
            return Ok(());
        }
        self.forward.take();
        self.task.release();
        let closed = self.state.close(scope).await;
        self.state.chunks.borrow_mut().clear();
        self.state.failures.borrow_mut().clear();
        self.state.thrown.take();
        closed
    }
}

impl<J: Js> delegate::Producer<J> for Run<J> {
    fn step<'a>(
        &'a self,
        scope: &'a promise::Scope<J>,
        action: delegate::Action,
        value: J::Value,
    ) -> delegate::FutureResult<'a, J> {
        Box::pin(async move {
            let js = self.state.js;
            match action {
                delegate::Action::Next => self.advance(scope).await,
                delegate::Action::Return => {
                    self.finish(scope, true).await?;
                    item(js, scope.wait_result(Ok(value)).await?, true)
                }
                delegate::Action::Throw => {
                    self.finish(scope, true).await?;
                    Err(js.throw(value))
                }
            }
        })
    }
}

fn item<J: Js>(js: J, value: J::Value, done: bool) -> JsResult<J> {
    js.record(&[("value", value), ("done", js.boolean(done))])
}

/// The provider has the task and host in hand.
/// Start their demand iterator here, retaining the host's redirect identity.
pub(super) fn start<J: Js>(js: J, hooks: &J::Value, [task, host, options]: [J::Value; 3]) -> JsResult<J> {
    let redirect = js.get_static(&js.get_static(hooks, "RedirectError")?, "is")?;
    let args = js.array(&[task, host, options, redirect])?;
    super::task_iterator::open(js, &args)
}
