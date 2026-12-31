//! Newline-delimited JSON streams with bounded shutdown and request evidence.
use super::{McpError, McpHandler, McpRequest, McpResponse};
pub use crate::core::node::mcp_server::{McpCloseError, McpServerState};
use crate::{
    Cancel, IntegrationStatus, OperationEvidence,
    core::{
        mcp::client::stdio::Line,
        node::mcp_server::{Boundary, settle},
    },
    evidence::Observer,
    observability::Logger,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{Mutex, OnceCell},
    task::JoinHandle,
};

/// State and pending response count observed at shutdown.
pub type McpServerCloseReport = crate::core::node::mcp_server::McpServerCloseReport;

const FAMILY: &str = "mcp-stdio-server";

/// Configure a long-lived server on a pair of standard streams.
pub struct McpStdioServer {
    handler: McpHandler,
    timeout: Duration,
    events: Observer,
    logger: Option<Logger>,
}
impl McpStdioServer {
    /// Serve one request at a time, with a 30 second close deadline.
    pub fn new(handler: McpHandler) -> Self {
        Self {
            handler,
            timeout: Duration::from_secs(30),
            events: Observer::default(),
            logger: None,
        }
    }
    /// Set a nonzero deadline for settling active writes and closing the writer.
    pub fn close_timeout(mut self, timeout: Duration) -> Result<Self, McpError> {
        if timeout.is_zero() {
            return Err(McpError::new("closeTimeoutMs must be a positive safe integer"));
        }
        self.timeout = timeout;
        Ok(self)
    }
    /// Send observations to this logger. Disabled by default.
    pub fn logger(mut self, logger: Logger) -> Self {
        self.logger = Some(logger);
        self
    }
    /// Observe content-free operation records. Disabled by default.
    pub fn on_evidence(mut self, callback: impl Fn(OperationEvidence) + Send + Sync + 'static) -> Self {
        self.events = Observer::new(callback);
        self
    }
    /// Start a worker on the current Tokio runtime. Closing the handle stops admission before draining.
    pub fn serve<R, W>(self, reader: R, writer: W) -> McpServerHandle
    where
        R: AsyncBufRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let state = State {
            observer: self.events.scoped(self.logger),
            ..Default::default()
        };
        let worker = tokio::spawn(run(self.handler, reader, writer, state.clone()));
        McpServerHandle {
            state,
            worker: Mutex::new(worker),
            timeout: self.timeout,
            report: OnceCell::new(),
        }
    }
}

#[derive(Clone, Default)]
struct State {
    stop: Cancel,
    pending: Arc<AtomicU32>,
    observer: Observer,
}

/// A running server. Drop aborts the stream worker. Use close to drain and observe shutdown.
pub struct McpServerHandle {
    state: State,
    worker: Mutex<JoinHandle<Result<(), McpError>>>,
    timeout: Duration,
    report: OnceCell<McpServerCloseReport>,
}
impl Drop for McpServerHandle {
    fn drop(&mut self) {
        self.worker.get_mut().abort();
    }
}
impl McpServerHandle {
    /// Wait for the first close result. Concurrent and subsequent calls share the same report.
    pub async fn close(&self, signal: &Cancel) -> &McpServerCloseReport {
        self.close_with(signal, || std::future::ready(Ok(()))).await
    }
    /// Also start closing an application-owned transport. Only the first supplied callback runs.
    pub async fn close_with<F>(&self, signal: &Cancel, shutdown: impl FnOnce() -> F) -> &McpServerCloseReport
    where
        F: Future<Output = Result<(), McpError>> + Send + 'static,
    {
        self.report
            .get_or_init(|| async {
                let operation = self.state.observer.begin(FAMILY, &["close"]);
                self.state.stop.cancel("MCP server closed");
                let external = tokio::spawn(shutdown());
                let abort = external.abort_handle();
                let done = async {
                    let (writer, transport) = tokio::join!(async { (&mut *self.worker.lock().await).await }, external);
                    matches!(writer, Ok(Ok(()))) && matches!(transport, Ok(Ok(())))
                };
                let boundary = settle(done, tokio::time::sleep(self.timeout), signal.cancelled()).await;
                abort.abort();
                let report = boundary.report(self.state.pending.load(Ordering::Acquire));
                let (status, code) = match boundary {
                    Boundary::Complete => (IntegrationStatus::Success, None),
                    Boundary::Aborted => (IntegrationStatus::Aborted, None),
                    _ => (IntegrationStatus::Error, report.error.as_ref().map(|e| e.code)),
                };
                operation.complete(status, code);
                report
            })
            .await
    }
}

/// Serve borrowed streams until EOF or cancellation. Each response is flushed separately.
/// Use McpStdioServer for a handle with bounded close, logging and cleanup diagnostics.
pub async fn serve_stdio<R, W>(handler: McpHandler, reader: R, writer: W, cancel: Cancel) -> Result<(), McpError>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    tokio::select! {
        biased;
        _=cancel.cancelled()=>Ok(()),
        result=run(handler,reader,writer,State::default())=>result,
    }
}
fn transport_error(_: std::io::Error) -> McpError {
    McpError::new("MCP stdio transport failed")
}

async fn run<R, W>(handler: McpHandler, mut reader: R, mut writer: W, state: State) -> Result<(), McpError>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buffer = Vec::new();
    let limit = handler.options().max_input_bytes;
    let budget = Duration::from_millis(handler.options().operation_timeout_ms.into());
    loop {
        buffer.clear();
        let mut frame = (&mut reader).take(u64::from(limit) + 1);
        let count = tokio::select! {
            biased;
            _=state.stop.cancelled()=>break,
            _=tokio::time::sleep(budget)=>return Err(McpError::new("MCP stdio read timed out")),
            count=frame.read_until(b'\n',&mut buffer)=>count.map_err(transport_error)?,
        };
        if count == 0 {
            break;
        }
        let Some(value) = Line::decode(&buffer, limit)? else {
            continue;
        };
        let request: McpRequest = serde_json::from_value(value).map_err(|_| McpError::new("Invalid MCP request"))?;
        if request.is_notification() {
            continue;
        }
        state.pending.store(1, Ordering::Release);
        let scope = state.observer.begin(FAMILY, &["request"]);
        let sent = respond(&handler, request, &mut writer).await;
        state.pending.store(0, Ordering::Release);
        let code = sent
            .as_ref()
            .map_or(Some("MCP_STDIO_SEND_FAILED"), |reply| reply.error_code());
        let status = if code.is_some() {
            IntegrationStatus::Error
        } else {
            IntegrationStatus::Success
        };
        scope.complete(status, code);
        sent?;
    }
    let grace = Duration::from_millis(handler.options().teardown_timeout_ms.into());
    tokio::time::timeout(grace, writer.shutdown())
        .await
        .map_err(|_| McpError::new("MCP stdio shutdown timed out"))?
        .map_err(transport_error)
}

async fn respond(
    handler: &McpHandler,
    request: McpRequest,
    writer: &mut (impl AsyncWrite + Unpin),
) -> Result<McpResponse, McpError> {
    let response = handler
        .handle(request, Cancel::new())
        .await
        .ok_or_else(|| McpError::new("Missing MCP response"))?;
    let mut bytes = serde_json::to_vec(&response).map_err(|_| McpError::new("Invalid MCP response"))?;
    bytes.push(b'\n');
    let budget = Duration::from_millis(handler.options().operation_timeout_ms.into());
    let send = async {
        writer.write_all(&bytes).await?;
        writer.flush().await
    };
    tokio::time::timeout(budget, send)
        .await
        .map_err(|_| McpError::new("MCP stdio write timed out"))?
        .map_err(transport_error)?;
    Ok(response)
}
