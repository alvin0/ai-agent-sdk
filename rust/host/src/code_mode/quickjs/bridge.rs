//! Keep borrowed tool capabilities on the calling task. The worker receives only typed requests and replies.
use super::{CodeModeBridge, CodeModeError, QuickJsCodeExecutor, QuickJsMode};
use rquickjs::{Ctx, Exception, Function, IntoJs, Value};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    num::NonZeroUsize,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

enum Action {
    Call(String, serde_json::Value, bool),
    Load(String),
}
impl Action {
    async fn handle(self, bridge: &mut CodeModeBridge<'_>) -> Result<String, CodeModeError> {
        let body = match self {
            Self::Load(handle) => {
                let value = bridge.load(&handle)?;
                let p = value.provenance;
                json!({"value":value.value,"schema":value.schema,"provenance":{
                    "callId":p.call_id,"parentCallId":p.parent_call_id,"toolName":p.tool_name,"storedAt":p.stored_at
                }})
            }
            Self::Call(name, args, retain) => tool_reply(bridge.call(&name, args, retain).await?),
        };
        Ok(body.to_string())
    }
}

fn tool_reply(result: crate::code_mode::NestedToolResult) -> serde_json::Value {
    let mut body = json!({"value":result.value,"schema":result.schema});
    if let Some(map) = body.as_object_mut() {
        if let Some(handle) = result.handle {
            map.insert("handle".into(), json!(handle));
        }
        if let Some(reason) = result.retain_refused {
            map.insert("retainRefused".into(), json!(reason));
        }
    }
    body
}

type Reply = Result<String, String>;
pub(super) struct Job(Action, oneshot::Sender<Reply>);

pub(super) async fn drive(mut receiver: mpsc::Receiver<Job>, bridge: &mut CodeModeBridge<'_>) {
    while let Some(Job(action, response)) = receiver.recv().await {
        let result = action
            .handle(bridge)
            .await
            .map_err(|e| format!("{}: {}", e.code, e.message));
        if response.send(result).is_err() {
            break;
        }
    }
}

/// A queued call retains handles in the guest heap, not a second copy of its payload.
enum Input<'js> {
    Call(rquickjs::String<'js>, rquickjs::String<'js>, bool),
    Load(rquickjs::String<'js>),
}

impl Input<'_> {
    fn action(&self, max: NonZeroUsize) -> Result<Action, String> {
        let string = |s: &rquickjs::String<'_>| s.to_string().map_err(|_| "PROGRAM_INVALID_ARGUMENTS");
        match self {
            Self::Load(handle) => Ok(Action::Load(string(handle)?)),
            Self::Call(tool, args, retain) => {
                let raw = string(args)?;
                if raw.len() > max.get() {
                    return Err("PROGRAM_INVALID_ARGUMENTS".into());
                }
                let args = serde_json::from_str(&raw).map_err(|_| "PROGRAM_INVALID_ARGUMENTS")?;
                Ok(Action::Call(string(tool)?, args, *retain))
            }
        }
    }
}
struct Deferred<'js> {
    input: Input<'js>,
    success: Function<'js>,
    failure: Function<'js>,
}

pub(super) struct Port {
    send: mpsc::Sender<Job>,
    stop: Arc<AtomicBool>,
    mode: QuickJsMode,
    maximum: NonZeroUsize,
    waiting: Cell<Duration>,
    projecting: Cell<bool>,
}
impl Port {
    pub(super) fn new(send: mpsc::Sender<Job>, options: &QuickJsCodeExecutor, stop: Arc<AtomicBool>) -> Rc<Self> {
        Rc::new(Self {
            send,
            stop,
            mode: options.mode,
            maximum: options.limit(),
            waiting: Cell::default(),
            projecting: Cell::default(),
        })
    }
    pub(super) fn mode(&self) -> QuickJsMode {
        self.mode
    }
    pub(super) fn interrupt(&self, start: Instant, budget: Duration) -> bool {
        self.stop.load(Ordering::Acquire) || start.elapsed().saturating_sub(self.waiting.get()) >= budget
    }
    pub(super) fn projecting(&self) -> bool {
        self.projecting.get()
    }
    fn request(&self, input: &Input<'_>) -> Reply {
        let action = input.action(self.maximum)?;
        let start = Instant::now();
        let (tx, rx) = oneshot::channel();
        self.send.blocking_send(Job(action, tx)).map_err(|_| "PROGRAM_CLOSED")?;
        let reply = rx.blocking_recv().map_err(|_| "PROGRAM_CLOSED")?;
        self.waiting.set(self.waiting.get() + start.elapsed());
        self.mode.reply(reply?, self.maximum)
    }
}

pub(super) struct Queue<'js> {
    port: Rc<Port>,
    calls: RefCell<VecDeque<Deferred<'js>>>,
}
impl<'js> Queue<'js> {
    pub(super) fn install(ctx: &Ctx<'js>, port: Rc<Port>) -> rquickjs::Result<Rc<Self>> {
        let queue = Rc::new(Self {
            port,
            calls: RefCell::default(),
        });
        let call = queue.clone();
        let load = queue.clone();
        let grant = Function::new(ctx.clone(), move |ctx: Ctx<'js>, name, args, retain| {
            call.submit(ctx, Input::Call(name, args, retain))
        })?;
        let saved = Function::new(ctx.clone(), move |ctx: Ctx<'js>, handle| {
            load.submit(ctx, Input::Load(handle))
        })?;
        ctx.globals().set("__callTool", grant)?;
        ctx.globals().set("__loadResult", saved)?;
        Ok(queue)
    }
    fn submit(&self, ctx: Ctx<'js>, input: Input<'js>) -> rquickjs::Result<Value<'js>> {
        if self.port.projecting.get() {
            return Err(Exception::throw_message(
                &ctx,
                "PROGRAM_CLOSED: result projection has started",
            ));
        }
        if self.port.mode == QuickJsMode::Sync {
            return self
                .port
                .request(&input)
                .map_err(|e| Exception::throw_message(&ctx, &e))?
                .into_js(&ctx);
        }
        let (promise, success, failure) = ctx.promise()?;
        self.calls.borrow_mut().push_back(Deferred {
            input,
            success,
            failure,
        });
        Ok(promise.into_value())
    }
    pub(super) fn next(&self, ctx: &Ctx<'js>) -> rquickjs::Result<bool> {
        let Some(call) = self.calls.borrow_mut().pop_front() else {
            return Ok(false);
        };
        match self.port.request(&call.input) {
            Ok(reply) => call.success.call::<_, ()>((reply,))?,
            Err(message) => call
                .failure
                .call::<_, ()>((Exception::from_message(ctx.clone(), &message)?,))?,
        }
        Ok(true)
    }
    pub(super) fn project(&self) {
        self.port.projecting.set(true);
        self.calls.borrow_mut().clear();
    }
}
