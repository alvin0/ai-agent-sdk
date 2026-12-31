//! Newline-delimited JSON streams with bounded shutdown and request evidence.
use super::{McpError, McpHandler, McpResponse};
use crate::core::mcp::handler::PendingWrites;
pub use crate::core::node::mcp_server::{McpCloseError, McpServerState};
use crate::{
    Cancel, IntegrationStatus, OperationEvidence,
    core::{
        mcp::handler::StdioSession,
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
    /// Serve calls concurrently with a single writer and a 30 second close deadline.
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
    /// Report invalid peer messages without ending the connection. Ignored by default.
    pub fn on_error(mut self, callback: impl Fn(McpError) + Send + Sync + 'static) -> Self {
        self.handler.0 = self.handler.0.on_http_error(callback);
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

async fn read_frame(
    reader: &mut (impl AsyncBufRead + Unpin),
    buffer: &mut Vec<u8>,
    handler: &McpHandler,
) -> Result<usize, McpError> {
    buffer.clear();
    // No response is due while the client is idle. Bound completion of a started line.
    if reader.fill_buf().await.map_err(transport_error)?.is_empty() {
        return Ok(0);
    }
    let budget = Duration::from_millis(handler.options().operation_timeout_ms.into());
    let mut frame = reader.take(u64::from(handler.options().max_input_bytes) + 1);
    tokio::time::timeout(budget, frame.read_until(b'\n', buffer))
        .await
        .map_err(|_| McpError::new("MCP stdio read timed out"))?
        .map_err(transport_error)
}

async fn run<R, W>(handler: McpHandler, mut reader: R, writer: W, state: State) -> Result<(), McpError>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut buffer = Vec::new();
    let peer = StdioSession::new(&handler.0);
    let mut writer = Mutex::new(writer);
    let budget = Duration::from_millis(handler.options().operation_timeout_ms.into());
    {
        let mut running = PendingWrites::default();
        while receive(
            read_frame(&mut reader, &mut buffer, &handler),
            &state.stop,
            &mut running,
        )
        .await?
        {
            if let Some(task) = peer.accept(&buffer)? {
                state.pending.fetch_add(1, Ordering::AcqRel);
                running.push(respond(task, &writer, &state, budget));
            }
        }
        while let Some(sent) = running.next().await {
            sent?;
        }
    }
    let grace = Duration::from_millis(handler.options().teardown_timeout_ms.into());
    tokio::time::timeout(grace, writer.get_mut().shutdown())
        .await
        .map_err(|_| McpError::new("MCP stdio shutdown timed out"))?
        .map_err(transport_error)
}

async fn receive(
    read: impl Future<Output = Result<usize, McpError>>,
    stop: &Cancel,
    running: &mut PendingWrites<impl Future<Output = Result<(), McpError>>>,
) -> Result<bool, McpError> {
    tokio::pin!(read);
    loop {
        tokio::select! {
            biased;
            _ = stop.cancelled() => return Ok(false),
            Some(sent) = running.next(), if !running.is_empty() => sent?,
            count = &mut read => return Ok(count? > 0),
        }
    }
}

async fn respond(
    work: impl Future<Output = Option<McpResponse>>,
    writer: &Mutex<impl AsyncWrite + Unpin>,
    state: &State,
    budget: Duration,
) -> Result<(), McpError> {
    let scope = state.observer.begin(FAMILY, &["request"]);
    let reply = work.await;
    let sent = match &reply {
        None => Ok(()),
        Some(response) => write_reply(writer, response, budget).await,
    };
    state.pending.fetch_sub(1, Ordering::AcqRel);
    let (status, code) = match (sent.is_ok(), reply) {
        (false, _) => (IntegrationStatus::Error, Some("MCP_STDIO_SEND_FAILED")),
        (true, None) => (IntegrationStatus::Aborted, None),
        (true, Some(packet)) if packet.error_code().is_some() => (IntegrationStatus::Error, packet.error_code()),
        _ => (IntegrationStatus::Success, None),
    };
    scope.complete(status, code);
    sent
}

async fn write_reply(
    writer: &Mutex<impl AsyncWrite + Unpin>,
    response: &McpResponse,
    budget: Duration,
) -> Result<(), McpError> {
    let mut bytes = serde_json::to_vec(response).map_err(|_| McpError::new("Invalid MCP response"))?;
    bytes.push(b'\n');
    let send = async {
        let mut sink = writer.lock().await;
        sink.write_all(&bytes).await?;
        sink.flush().await
    };
    tokio::time::timeout(budget, send)
        .await
        .map_err(|_| McpError::new("MCP stdio write timed out"))?
        .map_err(transport_error)
}
