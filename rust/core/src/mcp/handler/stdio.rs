//! Dispatch independent standard-stream requests and route peer cancellations by typed id.
use super::{
    Cancel, Id, McpError, McpHandler, McpResponse, Method,
    frame::{Invalid, parse},
};
use crate::mcp::client::stdio::Line;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
struct Active {
    signal: Cancel,
    withdrawn: AtomicBool,
}

/// A single peer's in-flight requests. No calls are pending on creation.
pub struct StdioSession<'a> {
    handler: &'a McpHandler,
    active: Mutex<HashMap<Id, Arc<Active>>>,
}

impl<'a> StdioSession<'a> {
    /// Scope cancellation and diagnostics to this connection.
    pub fn new(handler: &'a McpHandler) -> Self {
        Self {
            handler,
            active: Mutex::default(),
        }
    }

    /// Apply notifications immediately. Each admitted call can be polled independently.
    /// A peer cancellation signals the matching tool or agent and suppresses the reply.
    pub fn accept(&self, bytes: &[u8]) -> Result<Option<impl Future<Output = Option<McpResponse>> + '_>, McpError> {
        let Some(body) = Line::parse(bytes, self.handler.options.max_input_bytes)? else {
            return Ok(None);
        };
        let request = match parse(body) {
            Ok(Some(request)) => request,
            Ok(None) => return Ok(None),
            Err(Invalid) => {
                self.handler.rejected("Invalid MCP request".into());
                return Ok(None);
            }
        };
        let Some(id) = request.id.clone() else {
            if let Method::Cancel { params } = request.method {
                self.withdraw(&params.request_id, params.reason);
            }
            return Ok(None);
        };
        let call = Arc::new(Active::default());
        self.active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id.clone(), call.clone());
        Ok(Some(async move {
            let response = self.handler.handle(request, call.signal.clone()).await;
            let mut active = self.active.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if active.get(&id).is_some_and(|entry| Arc::ptr_eq(entry, &call)) {
                active.remove(&id);
            }
            if call.withdrawn.load(Ordering::Acquire) {
                None
            } else {
                response
            }
        }))
    }

    fn withdraw(&self, id: &Id, reason: Option<String>) {
        let call = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
        if let Some(call) = call {
            call.withdrawn.store(true, Ordering::Release);
            call.signal
                .cancel(reason.unwrap_or_else(|| "This operation was aborted".into()));
        }
    }
}

/// Independent request-and-write jobs for one peer. Defaults to an empty set.
pub struct PendingWrites<F>(futures_util::stream::FuturesUnordered<F>);

impl<F> Default for PendingWrites<F> {
    fn default() -> Self {
        Self(futures_util::stream::FuturesUnordered::new())
    }
}

impl<F: Future<Output = Result<(), McpError>>> PendingWrites<F> {
    /// Begin servicing a request without waiting for earlier replies.
    pub fn push(&self, job: F) {
        self.0.push(job);
    }
    /// Whether shutdown can finish without waiting for another reply.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Poll all unsettled requests until one settles. Returns None after draining.
    pub async fn next(&mut self) -> Option<Result<(), McpError>> {
        futures_util::StreamExt::next(&mut self.0).await
    }
}
