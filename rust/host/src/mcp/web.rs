//! Rust HTTP integration for servers that accept complete requests.
use super::{HttpRequest, HttpResponse, McpError, McpHandler, McpRequestAuthInfo, McpServerEvent};
use super::{McpServerErrorContext, McpServerFailure};
use crate::{Cancel, IntegrationStatus, evidence::Observer};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};
use tokio::time::sleep;

type Listener = Arc<dyn Fn(McpServerEvent) + Send + Sync>;

/// Notification section of the MCP handler. Subscribers receive events in publication order.
#[derive(Clone)]
pub struct McpNotifier {
    shutdown: Cancel,
    listeners: Vec<Listener>,
}
impl McpNotifier {
    fn publish(&self, event: McpServerEvent) {
        if self.shutdown.reason().is_some() {
            return;
        }
        for listener in &self.listeners {
            let _observed = catch_unwind(AssertUnwindSafe(|| listener(event.clone())));
        }
    }
    /// Publish a tools/list change.
    pub fn tools_changed(&self) {
        self.publish(McpServerEvent::ToolsListChanged);
    }
    /// Publish a prompts/list change.
    pub fn prompts_changed(&self) {
        self.publish(McpServerEvent::PromptsListChanged);
    }
    /// Publish a resources/list change.
    pub fn resources_changed(&self) {
        self.publish(McpServerEvent::ResourcesListChanged);
    }
    /// Publish a resources/updated notification for one URI.
    pub fn resource_updated(&self, uri: impl Into<String>) {
        self.publish(McpServerEvent::ResourceUpdated { uri: uri.into() });
    }
}

/// Stateless HTTP server. The application owns the listener, authentication and body reads.
pub struct McpWebServer {
    handler: crate::core::mcp::handler::McpHandler,
    notify: McpNotifier,
    evidence: Observer,
    logger: Option<crate::observability::Logger>,
}
impl McpWebServer {
    /// Serve a catalog. Default timeout is 2,147,483,647 milliseconds.
    pub fn new(handler: McpHandler) -> Self {
        Self {
            handler: handler.0,
            evidence: Default::default(),
            logger: None,
            notify: McpNotifier {
                shutdown: Cancel::new(),
                listeners: vec![],
            },
        }
    }
    /// Receive invalid HTTP envelope diagnostics. Ignored by default.
    pub fn on_http_error(mut self, callback: impl Fn(McpError) + Send + Sync + 'static) -> Self {
        self.handler = self.handler.on_http_error(callback);
        self
    }
    /// Observe private operation failures. Defaults to no reporter.
    pub fn on_error<F: Future<Output = ()> + Send + 'static>(
        mut self,
        callback: impl Fn(McpServerFailure, McpServerErrorContext) -> F + Send + Sync + 'static,
    ) -> Self {
        self.handler = self.handler.on_error(callback);
        self
    }
    /// Observe operation and attempt records. No subscriber by default.
    pub fn on_evidence(mut self, listener: impl Fn(crate::OperationEvidence) + Send + Sync + 'static) -> Self {
        self.evidence = Observer::new(listener);
        self.attach()
    }
    /// Send content-free request evidence to a runtime logger. Disabled by default.
    pub fn logger(mut self, logger: crate::observability::Logger) -> Self {
        self.logger = Some(logger);
        self.attach()
    }
    fn attach(mut self) -> Self {
        let observer = self.evidence.scoped(self.logger.clone());
        self.handler = self.handler.on_call(move |kind| {
            let log = observer.begin("mcp-web-server", &[kind.label()]);
            move |status, code: Option<String>| log.complete(status, code.as_deref())
        });
        self
    }
    /// Subscribe a transport to notifications. No observers by default.
    pub fn on_event(mut self, f: impl Fn(McpServerEvent) + Send + Sync + 'static) -> Self {
        self.notify.listeners.push(Arc::new(f));
        self
    }
    /// Obtain a publisher which stops when the server is closed.
    pub fn notifier(&self) -> McpNotifier {
        self.notify.clone()
    }
    /// Stop admission and interrupt in-flight HTTP operations. Idempotent.
    pub async fn close(&self) {
        self.notify.shutdown.cancel("MCP server closed");
    }

    /// Accept one HTTP request. Pass only verified authentication metadata.
    pub async fn fetch(
        &self,
        request: HttpRequest,
        auth: Option<McpRequestAuthInfo>,
        cancel: Cancel,
    ) -> Result<HttpResponse<Vec<u8>>, McpError> {
        let observation = self
            .evidence
            .scoped(self.logger.clone())
            .begin("mcp-web-server", &["request"]);
        let response = self.run(request, auth, cancel).await;
        match &response {
            Ok(reply) if reply.status < 500 => observation.complete(IntegrationStatus::Success, None),
            Ok(reply) => observation.complete(IntegrationStatus::Error, Some(&format!("HTTP_{}", reply.status))),
            Err(_) => observation.complete(IntegrationStatus::Aborted, None),
        }
        response
    }
    async fn run(
        &self,
        request: HttpRequest,
        auth: Option<McpRequestAuthInfo>,
        cancel: Cancel,
    ) -> Result<HttpResponse<Vec<u8>>, McpError> {
        let scope = Cancel::new();
        let message = tokio::select! {
            biased;
            reason=self.notify.shutdown.cancelled()=>reason,
            reason=cancel.cancelled()=>reason,
            result=self.handler.fetch(request,auth,scope.clone())=>return result
        };
        scope.cancel(message);
        Err(McpError::new(message))
    }
}

impl McpWebServer {
    /// Read at most the adapter limit plus one byte before dispatching a streamed request.
    /// A body already supplied in the request bypasses the stream and still faces the handler input limit.
    pub async fn fetch_stream(
        &self,
        (mut request, reader): (HttpRequest, impl tokio::io::AsyncRead),
        auth: Option<McpRequestAuthInfo>,
        cancel: Cancel,
    ) -> Result<HttpResponse<Vec<u8>>, McpError> {
        use tokio::io::AsyncReadExt;
        if request.body.is_some() || matches!(request.method.to_ascii_uppercase().as_str(), "GET" | "HEAD") {
            return self.fetch(request, auth, cancel).await;
        }
        if let Some(reply) = self.handler.reject_body(&request, 0) {
            return Ok(reply);
        }
        let mut body = Vec::new();
        let reader = reader.take(u64::from(self.handler.options().max_request_body_size) + 1);
        tokio::pin!(reader);
        let deadline = std::time::Duration::from_millis(self.handler.options().operation_timeout_ms.into());
        tokio::select! {
            biased;
            reason=self.notify.shutdown.cancelled()=>return Err(McpError::new(reason)),
            reason=cancel.cancelled()=>return Err(McpError::new(reason)),
            _=sleep(deadline)=>return Err(McpError::new("MCP request body timed out")),
            read=reader.read_to_end(&mut body)=>read.map_err(|_|McpError::new("MCP body read failed"))?,
        };
        if let Some(reply) = self.handler.reject_body(&request, body.len()) {
            return Ok(reply);
        }
        request.body = Some(body);
        self.fetch(request, auth, cancel).await
    }
}
