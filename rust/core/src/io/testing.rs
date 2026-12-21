//! Deterministic host with a manually advanced clock and queued effects.

use super::{AbortController, AbortSignal, ByteStream, Host, HostError, HttpRequest, HttpResponse, LogLevel, Value};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

pub enum BodyStep {
    Chunk(Vec<u8>),
    Wait(u64),
    Fail(HostError),
}

#[derive(Default)]
struct Clock {
    ms: Cell<u64>,
    tick: RefCell<AbortController>,
}

impl Clock {
    async fn sleep(&self, ms: u64) {
        let deadline = self.ms.get().saturating_add(ms);
        while self.ms.get() < deadline {
            let tick = self.tick.borrow().signal();
            tick.aborted().await;
        }
    }
}

pub struct ScriptedBody {
    steps: VecDeque<BodyStep>,
    clock: Rc<Clock>,
    open_bodies: Rc<Cell<usize>>,
}

impl ByteStream for ScriptedBody {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, HostError> {
        loop {
            match self.steps.pop_front() {
                Some(BodyStep::Chunk(bytes)) => return Ok(Some(bytes)),
                Some(BodyStep::Fail(error)) => return Err(error),
                Some(BodyStep::Wait(ms)) => self.clock.sleep(ms).await,
                None => return Ok(None),
            }
        }
    }
}

impl Drop for ScriptedBody {
    fn drop(&mut self) {
        self.open_bodies.set(self.open_bodies.get() - 1);
    }
}

type ScriptedResponse = Result<HttpResponse<Option<Vec<BodyStep>>>, HostError>;

#[derive(Default)]
pub struct ScriptedHost {
    clock: Rc<Clock>,
    open_bodies: Rc<Cell<usize>>,
    pub responses: RefCell<VecDeque<ScriptedResponse>>,
    pub requests: RefCell<Vec<HttpRequest>>,
    pub callback_results: RefCell<VecDeque<Result<Value, HostError>>>,
    pub calls: RefCell<Vec<(String, Value)>>,
    pub logs: RefCell<Vec<(LogLevel, String)>>,
}

impl ScriptedHost {
    pub fn advance_ms(&self, ms: u64) {
        self.clock.ms.set(self.clock.ms.get().saturating_add(ms));
        let tick = self.clock.tick.take();
        tick.abort(Value::Null);
    }

    pub fn open_bodies(&self) -> usize {
        self.open_bodies.get()
    }
}

impl Host for ScriptedHost {
    type Body = Option<ScriptedBody>;

    async fn fetch(&self, request: HttpRequest, signal: &AbortSignal) -> Result<HttpResponse<Self::Body>, HostError> {
        signal
            .race(async {
                self.requests.borrow_mut().push(request);
                let response = self
                    .responses
                    .borrow_mut()
                    .pop_front()
                    .ok_or_else(|| HostError::Other("no scripted response".into()))??;
                Ok(HttpResponse {
                    status: response.status,
                    headers: response.headers,
                    body: response.body.map(|steps| {
                        self.open_bodies.set(self.open_bodies.get() + 1);
                        ScriptedBody {
                            steps: steps.into(),
                            clock: Rc::clone(&self.clock),
                            open_bodies: Rc::clone(&self.open_bodies),
                        }
                    }),
                })
            })
            .await
    }

    async fn sleep(&self, ms: u64, signal: &AbortSignal) -> Result<(), HostError> {
        signal
            .race(async {
                self.clock.sleep(ms).await;
                Ok(())
            })
            .await
    }

    fn now_ms(&self) -> f64 {
        self.clock.ms.get() as f64
    }

    fn random_bytes(&self, output: &mut [u8]) -> Result<(), HostError> {
        output.fill(0);
        Ok(())
    }

    async fn call(&self, callback: &str, payload: Value, signal: &AbortSignal) -> Result<Value, HostError> {
        signal
            .race(async {
                self.calls.borrow_mut().push((callback.into(), payload));
                self.callback_results
                    .borrow_mut()
                    .pop_front()
                    .unwrap_or_else(|| Err(HostError::Other("no scripted callback result".into())))
            })
            .await
    }

    fn log(&self, level: LogLevel, message: &str) {
        self.logs.borrow_mut().push((level, message.into()));
    }
}
