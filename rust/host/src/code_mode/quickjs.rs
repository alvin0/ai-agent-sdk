//! One isolated runtime per invocation, no module loader or host I/O bindings.
mod bridge;
mod engine;
mod lifecycle;
use super::{CodeModeBridge, CodeModeError, CodeModeExecutor, CodeModeRequest, CodeModeRunResult};
use crate::core::code_mode::quickjs::{self, REPLY_BYTES};
use lifecycle::{OnDrop, Worker};
pub use quickjs::QuickJsMode;
use std::{
    num::NonZeroUsize,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    thread,
    time::Duration,
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, sleep_until, timeout},
};

/// Lifecycle of an isolated worker. Detached is only emitted for late shutdown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum QuickJsWorkerEvent {
    /// A worker has started for an admitted program.
    Started,
    /// The caller stopped waiting after the grace period. The VM remains counted until release.
    Detached,
    /// All interpreter state has been released.
    Exited,
}

/// Isolated QuickJS executor. Defaults to async, a 256 KiB reply limit and no observer.
/// Each invocation supplies its own wall, CPU, heap, source, logs and projection limits.
/// A named OS thread with a 2 MiB stack owns the VM. The caller waits up to 50 ms after
/// cancellation or the wall deadline for cooperative interruption. Native guest operations can
/// run longer. Rust cannot safely kill such a thread in process. A late worker has no tool
/// access and cannot delay Tokio shutdown. Two detached workers block new starts by default.
/// Use [Self::set_detached_worker_limit] to change the process-wide threshold. A refusal returns
/// a CodeModeError with code QUICKJS_WORKER_LIMIT. For forcible termination, use a separate process.
/// Only the program's granted tools are available. File, module, process and network APIs are absent.
#[derive(Clone, Default)]
pub struct QuickJsCodeExecutor {
    mode: QuickJsMode,
    reply: Option<NonZeroUsize>,
    listener: Option<Arc<dyn Fn(QuickJsWorkerEvent) + Send + Sync>>,
}
impl QuickJsCodeExecutor {
    /// Choose promise-based calls (default) or synchronous calls.
    pub fn mode(mut self, mode: QuickJsMode) -> Self {
        self.mode = mode;
        self
    }
    /// Maximum bytes in an encoded child reply or argument. Defaults to 262,144.
    pub fn max_reply_bytes(mut self, max: NonZeroUsize) -> Self {
        self.reply = Some(max);
        self
    }
    /// Receive best-effort worker diagnostics. A panicking callback cannot change the result.
    pub fn observer(mut self, listener: impl Fn(QuickJsWorkerEvent) + Send + Sync + 'static) -> Self {
        self.listener = Some(Arc::new(listener));
        self
    }
    fn observe(&self, event: QuickJsWorkerEvent) {
        if let Some(listener) = &self.listener {
            let _observed = catch_unwind(AssertUnwindSafe(|| listener(event)));
        }
    }
    fn limit(&self) -> NonZeroUsize {
        self.reply
            .or_else(|| usize::try_from(REPLY_BYTES).ok().and_then(NonZeroUsize::new))
            .unwrap_or(NonZeroUsize::MAX)
    }
}

const THREAD_STACK_BYTES: usize = 2 * 1024 * 1024;
type Response = Result<serde_json::Value, CodeModeError>;

impl CodeModeExecutor for QuickJsCodeExecutor {
    fn call_style(&self) -> super::CallStyle {
        match self.mode {
            QuickJsMode::Async => super::CallStyle::Async,
            QuickJsMode::Sync => super::CallStyle::Direct,
        }
    }

    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let ms = request.limits.wall_ms;
        let deadline = Instant::now() + Duration::from_millis(ms.into());
        let standalone = !bridge.supervised();
        let program = match self.mode.prepare(&request) {
            Ok(source) => source,
            Err(error) => return CodeModeRunResult::error(error),
        };
        if Self::at_limit() {
            return CodeModeRunResult::failure("QUICKJS_WORKER_LIMIT", "too many QuickJS workers are still stopping");
        }
        let signal = request.signal.clone();
        let worker = Worker::new(self.clone());
        let logs = engine::Transcript::default();
        let (send, recv) = mpsc::channel(1);
        let (tx, mut reply) = oneshot::channel();
        let launch = Launch {
            worker: worker.clone(),
            send,
            logs: logs.clone(),
            tx,
        };
        let thread = thread::Builder::new()
            .name("sdk-quickjs".into())
            .stack_size(THREAD_STACK_BYTES);
        if thread.spawn(move || launch.run(request, program)).is_err() {
            return CodeModeRunResult::error(failure());
        }
        let mut stop = OnDrop(Some(worker.clone()));
        let error = tokio::select! {
            biased;
            _=signal.cancelled()=>CodeModeError::aborted(),
            _=sleep_until(deadline), if standalone=>quickjs::deadline(&ms.to_string()),
            output=drive(recv,bridge,&mut reply)=>{
                stop.0=None;
                return logs.publish(output);
            }
        };
        // Dropping drive has already closed the bridge, including any pending child call.
        worker.interrupt();
        let output = logs.publish(Err(error));
        if timeout(Self::STOP_GRACE, reply).await.is_err() {
            worker.detach();
        }
        stop.0 = None;
        output
    }
}

async fn drive(
    recv: mpsc::Receiver<bridge::Job>,
    bridge: &mut CodeModeBridge<'_>,
    reply: &mut oneshot::Receiver<Response>,
) -> Response {
    let output = tokio::select! {
        result=&mut *reply=>result,
        ()=bridge::drive(recv,bridge)=>reply.await,
    };
    output.unwrap_or_else(|_| Err(failure()))
}

struct Launch {
    worker: Arc<Worker>,
    send: mpsc::Sender<bridge::Job>,
    logs: engine::Transcript,
    tx: oneshot::Sender<Response>,
}
impl Launch {
    fn run(self, request: CodeModeRequest, program: String) {
        let worker = self.worker;
        worker.options.observe(QuickJsWorkerEvent::Started);
        let output = catch_unwind(AssertUnwindSafe(|| {
            let port = bridge::Port::new(self.send, &worker.options, worker.stop.clone());
            engine::run(&request, &program, port, self.logs)
        }))
        .unwrap_or_else(|_| Err(failure()));
        worker.released();
        let _sent = self.tx.send(output);
    }
}

fn failure() -> CodeModeError {
    CodeModeError::new("EXECUTOR_FAILED", "executor failed")
}
