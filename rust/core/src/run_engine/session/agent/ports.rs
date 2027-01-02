//! Host capabilities for a migratable, single-owner session.
use super::OutputFormat;
use super::{Chunk, Error, Limits, Moment, ToolSchema};
use crate::run_engine::{JsonSession, Messages, ModelStage};
use futures_util::{Stream, StreamExt, task::AtomicWaker};
use serde::Serialize;
use std::{
    future::poll_fn,
    pin::Pin,
    sync::{Arc, Mutex, OnceLock, Weak},
    task::Poll,
};

/// Sample wall time and monotonic elapsed time together.
pub trait Clock: Send + Sync {
    /// Return a fresh sample. Elapsed time must never go backwards.
    fn now(&self) -> Moment;
}

/// Source of independent identities.
pub trait Random: Send + Sync {
    /// Fill the entire buffer with random bytes or return an error.
    fn fill(&self, bytes: &mut [u8]) -> Result<(), Error>;
}

#[derive(Default)]
struct Signal {
    reason: OnceLock<String>,
    waiters: Mutex<Vec<Weak<AtomicWaker>>>,
}

/// Cooperative cancellation. All clones observe the first reason.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Signal>);

impl Cancel {
    /// A new, independent signal.
    pub fn new() -> Self {
        Self::default()
    }

    /// Cancel once, waking every waiting task.
    pub fn cancel(&self, reason: impl Into<String>) {
        if self.0.reason.set(reason.into()).is_err() {
            return;
        }
        let waiters = std::mem::take(&mut *self.0.waiters.lock().unwrap_or_else(|e| e.into_inner()));
        for waiter in waiters.into_iter().filter_map(|w| w.upgrade()) {
            waiter.wake();
        }
    }

    /// Return the original cancellation reason.
    pub fn reason(&self) -> Option<&str> {
        self.0.reason.get().map(String::as_str)
    }

    /// Wait until cancellation, including cancellation before this call.
    pub async fn cancelled(&self) -> &str {
        let waiter = Arc::new(AtomicWaker::new());
        {
            let mut waiters = self.0.waiters.lock().unwrap_or_else(|e| e.into_inner());
            waiters.retain(|w| w.strong_count() != 0);
            waiters.push(Arc::downgrade(&waiter));
        }
        poll_fn(|cx| {
            waiter.register(cx.waker());
            self.reason().map_or(Poll::Pending, Poll::Ready)
        })
        .await
    }
}

/// The model's permitted use of tools. Omit to keep the provider's default.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ToolChoice {
    /// The model chooses whether to call a tool.
    Auto,
    /// No tool calls are permitted.
    None,
    /// The model must choose a tool.
    Required,
    /// Require this host tool by name.
    Tool(String),
    /// Require this provider operation.
    Native(super::NativeToolName),
}

impl ToolChoice {
    /// Stable name for logs.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::None => "none",
            Self::Required => "required",
            Self::Tool(_) => "tool",
            Self::Native(_) => "native",
        }
    }

    pub(crate) fn wire(&self) -> crate::model::ToolChoice {
        let name = match self {
            Self::Tool(name) => name.clone(),
            Self::Native(tool) => tool.name().into(),
            _ => return crate::model::ToolChoice::Mode(self.kind().into()),
        };
        crate::model::ToolChoice::Named(crate::model::ToolDefinition {
            name,
            fields: [("type".into(), self.kind().into())].into_iter().collect(),
        })
    }
}

impl Serialize for ToolChoice {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.wire().serialize(serializer)
    }
}

/// Complete model input. The engine shares immutable messages and tool schemas.
#[derive(Clone)]
#[non_exhaustive]
pub struct ModelRequest {
    pub(crate) retry_observer: Option<crate::composition::retry::schedule::Record>,
    pub(crate) attempts: super::AttemptLog,
    /// Stable conversation identity. Absent for a direct request outside a session.
    pub session_id: Option<String>,
    /// Provider route.
    pub provider: String,
    /// Model identity.
    pub model: String,
    /// Combined token window selected by the caller. The provider supplies the default.
    pub context_window: Option<u32>,
    /// Generation ceiling, absent for the provider default.
    pub max_tokens: Option<u32>,
    /// Provider-specific reasoning effort, absent by default.
    pub reasoning_effort: Option<String>,
    /// Full system instructions for this stage.
    pub system: Arc<str>,
    /// Ordered message projection, including any memory prompt.
    pub messages: Messages,
    /// Ordered catalog for this request.
    pub tools: Arc<[ToolSchema]>,
    /// Tools run by the provider, empty by default.
    pub native_tools: Arc<[super::NativeTool]>,
    /// Provider headers and body fields, absent by default.
    pub provider_options: Option<Arc<super::ProviderOptions>>,
    /// Tool selection, absent for the provider default.
    pub tool_choice: Option<ToolChoice>,
    /// Format override for this stage.
    pub output_format: Option<OutputFormat>,
    /// Effective limits of the session.
    pub limits: Limits,
    /// Cancellation of the active run.
    pub cancel: Cancel,
}

impl ModelRequest {
    /// Start a direct request with no messages, system instructions, tools or generation overrides.
    /// Uses the default limits and a fresh cancellation signal.
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            session_id: None,
            attempts: Default::default(),
            retry_observer: None,
            context_window: None,
            max_tokens: None,
            reasoning_effort: None,
            system: Arc::default(),
            messages: Default::default(),
            tools: Arc::default(),
            native_tools: Arc::default(),
            provider_options: None,
            tool_choice: None,
            output_format: None,
            limits: Default::default(),
            cancel: Default::default(),
        }
    }
}

/// Stable parts of an agent's requests. Resolution does not touch the host.
#[derive(Clone)]
pub struct RequestTemplate {
    pub(super) tools: Arc<[ToolSchema]>,
    pub(in crate::run_engine::session) definition: Arc<super::Definition>,
    system: Arc<str>,
    pub(super) image_policy: super::InputPolicy,
    pub(super) document_policy: super::InputPolicy,
    pub(super) target: Option<super::super::commands::Route>,
    requested_tokens: Option<u32>,
    format: Option<OutputFormat>,
    pub(in crate::run_engine::session) session_id: Option<String>,
}

impl RequestTemplate {
    pub(super) fn system_for(definition: &super::Definition) -> Result<Arc<str>, Error> {
        Ok(JsonSession::compose_system(
            definition.instructions.clone(),
            (definition.mode.name(), definition.can_ask()),
            definition.commentary.name(),
            None,
        )?
        .into())
    }

    pub(super) fn replace_system(&mut self, system: Arc<str>) {
        self.system = system;
    }

    /// Prepare fixed instructions once.
    pub fn new(definition: Arc<super::Definition>) -> Result<Self, Error> {
        let system = Self::system_for(&definition)?;
        Ok(Self {
            tools: definition.model_tools()?,
            format: definition.output_format.clone(),
            definition,
            system,
            image_policy: Default::default(),
            document_policy: Default::default(),
            target: None,
            requested_tokens: None,
            session_id: None,
        })
    }

    /// Select a checked output format for one invocation. Defaults to the agent format.
    pub fn with_output_format(&self, format: OutputFormat) -> Result<Self, Error> {
        format.validate()?;
        Ok(Self {
            format: Some(format),
            ..self.clone()
        })
    }

    pub(super) fn structured(&self) -> bool {
        self.format.as_ref().is_some_and(OutputFormat::structured)
    }

    /// Override the output ceiling for one invocation. Unset templates inherit the agent's limit.
    pub fn with_max_tokens(&self, tokens: u32) -> Result<Self, Error> {
        crate::agent_mode::definition::invocation_output(Some(tokens.into())).map_err(Error::config)?;
        Ok(Self {
            requested_tokens: Some(tokens),
            ..self.clone()
        })
    }

    /// Bound an explicit deadline by the summary timeout, when configured.
    pub fn summary_timeout(&self, deadline: std::time::Duration) -> std::time::Duration {
        self.definition
            .compaction
            .as_ref()
            .and_then(|policy| policy.summary_timeout)
            .map_or(deadline, |timeout| timeout.min(deadline))
    }

    /// Hard deadline requested by the application for the entire invocation.
    pub fn timeout(&self) -> Option<std::time::Duration> {
        self.definition.limits.timeout
    }

    /// Project a model effect to the current stage.
    pub fn request(&self, stage: ModelStage, messages: Messages, cancel: Cancel) -> ModelRequest {
        let tools = !self.tools.is_empty() || !self.definition.native_tools.is_empty();
        let change = stage.request_change(tools);
        let system = if change.force {
            crate::agent_loop::content::forced(&self.system).into()
        } else {
            self.system.clone()
        };
        let (max_tokens, reasoning_effort) =
            crate::run_engine::call_config::generation(&self.definition, self.requested_tokens, self.target.is_none());
        ModelRequest {
            context_window: self.definition.context_window,
            max_tokens,
            reasoning_effort,
            attempts: Default::default(),
            retry_observer: None,
            session_id: self.session_id.clone(),
            provider: self.provider().to_owned(),
            model: self.model().to_owned(),
            system,
            messages,
            tools: self.tools.clone(),
            native_tools: self.definition.native_tools.clone(),
            provider_options: self.definition.provider_options.clone(),
            tool_choice: if change.disable_tools {
                Some(ToolChoice::None)
            } else {
                self.definition.tool_choice.clone()
            },
            output_format: if change.text {
                Some(OutputFormat::Text)
            } else {
                self.format.clone()
            },
            limits: self.definition.limits,
            cancel,
        }
    }
}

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
