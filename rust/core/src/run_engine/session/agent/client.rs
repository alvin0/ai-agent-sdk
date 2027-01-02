//! Application-owned model streams and catalog callbacks.
use super::{Cancel, Chunk, Error, ModelRequest};
use crate::composition::registry::metadata::{ModelDiscovery, ResolvedModelInfo};
use futures_util::{Stream, StreamExt};
use std::pin::Pin;

type Teardown = Pin<Box<dyn Future<Output = Result<(), Error>> + Send>>;

/// A fallible model stream. A dispatch failure is its first item.
pub struct ModelStream(
    Pin<Box<dyn Stream<Item = Result<Chunk, Error>> + Send>>,
    Option<Teardown>,
);

impl ModelStream {
    /// Own a provider stream until completion, cancellation or drop.
    pub fn new(stream: impl Stream<Item = Result<Chunk, Error>> + Send + 'static) -> Self {
        Self(Box::pin(stream), None)
    }

    /// Add cleanup to run on early close, e.g. returning a provider lease. None by default.
    /// Runs await it before reporting a cancellation, timeout or rejected response.
    /// A retry decorator waits for this future before retrying. Natural exhaustion and
    /// synchronous drop discard it. The stream must release resources safely on drop.
    pub fn with_teardown(self, closing: impl Future<Output = ()> + Send + 'static) -> Self {
        self.with_close(async move {
            closing.await;
            Ok(())
        })
    }

    pub(crate) fn with_close(mut self, closing: impl Future<Output = Result<(), Error>> + Send + 'static) -> Self {
        self.1 = Some(Box::pin(closing));
        self
    }

    pub(crate) fn take_teardown(&mut self) -> Option<Teardown> {
        self.1.take()
    }

    /// Release the stream, then await optional cleanup. By default this returns immediately.
    /// A retry decorator applies its configured teardown timeout to this wait.
    pub async fn close(mut self) -> Result<(), Error> {
        let pending = self.take_teardown();
        drop(self);
        if let Some(closing) = pending {
            closing.await?;
        }
        Ok(())
    }

    /// Read one chunk without prefetching.
    pub async fn next(&mut self) -> Option<Result<Chunk, Error>> {
        let item = self.0.next().await;
        if item.is_none() {
            self.1 = None;
        }
        item
    }
}

/// A model provider. Streams are owned by their individual runs.
pub trait Model: Send + Sync {
    /// Discover advertised models. Absence from this list does not reject an explicit id.
    /// Providers without discovery advertise an empty list.
    fn list_models(&self, _provider: String, _cancel: Cancel) -> ModelDiscovery<Vec<ResolvedModelInfo>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// Resolve an explicit model. Defaults to the id as its label and static input capabilities.
    fn resolve_model(&self, provider: String, id: String, _cancel: Cancel) -> ModelDiscovery<ResolvedModelInfo> {
        let mut result = ResolvedModelInfo::new(provider, id);
        result.input_modalities = self.input_modalities(&result.model.id).map(<[_]>::to_vec);
        Box::pin(async move { Ok(result) })
    }

    /// Resolve metadata and capture this provider for a single dispatch. A provider can
    /// override this to retain a selected endpoint or credentials until the stream opens.
    fn prepare_call(
        self: std::sync::Arc<Self>,
        provider: String,
        id: String,
        cancel: Cancel,
    ) -> ModelDiscovery<PreparedAdapterCall>
    where
        Self: 'static,
    {
        Box::pin(async move {
            let model = self.resolve_model(provider, id, cancel).await?;
            Ok(PreparedAdapterCall::new(model, move |request| self.stream(request)))
        })
    }

    /// Advertised inputs for this model. The default accepts all types.
    fn input_modalities(&self, _model: &str) -> Option<&[super::InputModality]> {
        None
    }

    /// Start a call, returning its independent stream.
    fn stream(&self, request: ModelRequest) -> ModelStream;
}

impl<F, S> Model for F
where
    F: Fn(ModelRequest) -> S + Send + Sync,
    S: Stream<Item = Result<Chunk, Error>> + Send + 'static,
{
    fn stream(&self, request: ModelRequest) -> ModelStream {
        ModelStream::new(self(request))
    }
}

/// Supply a finite sequence of successful model chunks, for example in a test provider.
pub fn model_stream<const N: usize>(chunks: [Chunk; N]) -> impl Stream<Item = Result<Chunk, Error>> + Send {
    futures_util::stream::iter(chunks.into_iter().map(Ok))
}

/// A model resolved for one call. Dispatch uses exactly the adapter that prepared it.
/// Dropping the call before dispatch releases its resources without starting a stream.
pub struct PreparedAdapterCall {
    /// Capabilities of this selection. Includes the public provider and model id.
    pub model: ResolvedModelInfo,
    dispatch: Box<dyn FnOnce(ModelRequest) -> ModelStream + Send>,
}

impl PreparedAdapterCall {
    /// Capture a resolved model and its single-use stream factory.
    pub fn new(model: ResolvedModelInfo, dispatch: impl FnOnce(ModelRequest) -> ModelStream + Send + 'static) -> Self {
        Self {
            model,
            dispatch: Box::new(dispatch),
        }
    }

    /// Start one stream without another lookup.
    pub fn stream(self, request: ModelRequest) -> ModelStream {
        (self.dispatch)(request)
    }
}

/// Dispatch and preparation share the same cancellation and first-read deadline.
/// The pending future stays owned across interrupted reads.
pub struct ModelDispatch {
    pending: Option<ModelDiscovery<ModelStream>>,
    signal: Cancel,
    timeout: std::time::Duration,
    stream: Option<ModelStream>,
}

impl ModelDispatch {
    /// Prepare on the first read. No background work runs after drop.
    pub fn new(model: std::sync::Arc<dyn Model>, mut request: ModelRequest) -> Self {
        request.cancel = request.cancel.model_signal();
        let signal = request.cancel.clone();
        let timeout = request.limits.teardown_timeout.unwrap_or_else(|| {
            std::time::Duration::from_millis(crate::composition::retry::schedule::DEFAULT_TEARDOWN_MS)
        });
        let pending = Box::pin(async move {
            let prepared = model
                .prepare_call(request.provider.clone(), request.model.clone(), request.cancel.clone())
                .await?;
            Ok(prepared.stream(request))
        });
        Self {
            signal,
            timeout,
            pending: Some(pending),
            stream: None,
        }
    }

    /// Cancel just this call, release the stream, then return any outstanding cleanup.
    pub fn stop(mut self, reason: &str) -> Option<ModelCleanup> {
        self.signal.cancel(reason);
        let pending = self.stream.as_mut()?.take_teardown()?;
        Some(ModelCleanup {
            pending,
            timeout: self.timeout,
        })
    }

    /// Read one item, including a preparation failure as the first and only item.
    pub async fn next(&mut self) -> Option<Result<Chunk, Error>> {
        if let Some(pending) = &mut self.pending {
            let result = pending.await;
            self.pending = None;
            match result {
                Ok(stream) => self.stream = Some(stream),
                Err(error) => return Some(Err(error)),
            }
        }
        self.stream.as_mut()?.next().await
    }
}

/// An early close in progress. A host must keep the original deadline across polls.
pub struct ModelCleanup {
    pending: Teardown,
    timeout: std::time::Duration,
}

impl ModelCleanup {
    /// Maximum wait from the start of close. Defaults to 30 seconds.
    pub fn timeout(&self) -> std::time::Duration {
        self.timeout
    }

    /// Race cleanup against the host timer. Return whether the wait expired.
    pub async fn expired(&mut self, elapsed: impl Future<Output = ()>) -> bool {
        use futures_util::future::{Either, select};
        match select(self.pending.as_mut(), std::pin::pin!(elapsed)).await {
            Either::Left((result, _)) => matches!(result, Err(Error::Model {code,..})
                if code == crate::composition::retry::schedule::TIMEOUT_CODE),
            Either::Right(_) => true,
        }
    }

    /// Outcome of the bounded wait, shared by interrupted and refused calls.
    pub fn outcome(&self, expired: bool) -> crate::run_engine::turn::ModelClose {
        use crate::run_engine::turn::ModelClose;
        if expired {
            ModelClose::TeardownTimedOut {
                milliseconds: self.timeout.as_secs_f64() * 1000.0,
            }
        } else {
            ModelClose::Closed
        }
    }

    /// Settle a rejected response after the deadline or provider cleanup.
    pub fn receipt(&self, id: crate::run_engine::EffectId, expired: bool) -> crate::run_engine::Completion {
        crate::run_engine::Completion::ModelClosed {
            id,
            close: self.outcome(expired),
        }
    }
}
