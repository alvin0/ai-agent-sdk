//! Host capabilities for a migratable, single-owner session.
use super::OutputFormat;
use super::{Error, Limits, Moment, ToolSchema};
use crate::run_engine::{JsonSession, Messages, ModelStage};
use futures_util::task::AtomicWaker;
use serde::Serialize;
use std::{
    future::poll_fn,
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
    children: Mutex<Vec<Weak<Signal>>>,
}

/// Cooperative cancellation. All clones observe the first reason.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Signal>);

impl Cancel {
    /// A new, independent signal.
    pub fn new() -> Self {
        Self::default()
    }

    // The call can close without cancelling the run. A team close must reach
    // the provider immediately even while another member is being drained.
    pub(super) fn model_signal(&self) -> Self {
        let child = Self::new();
        let mut children = self.0.children.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(reason) = self.reason() {
            child.cancel(reason);
        } else {
            children.retain(|child| child.strong_count() != 0);
            children.push(Arc::downgrade(&child.0));
        }
        child
    }

    /// Cancel once, waking every waiting task.
    pub fn cancel(&self, reason: impl Into<String>) {
        if self.0.reason.set(reason.into()).is_err() {
            return;
        }
        let children = std::mem::take(&mut *self.0.children.lock().unwrap_or_else(|e| e.into_inner()));
        for child in children.into_iter().filter_map(|child| child.upgrade()) {
            Cancel(child).cancel(self.reason().unwrap_or_default());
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
    /// Caller metadata supplied by an accounting port. Absent for independent requests.
    pub invocation: Option<Arc<super::ModelInvocationContext>>,
    pub(crate) retry_observer: Option<crate::composition::retry::schedule::Record>,
    pub(crate) attempts: super::AttemptLog,
    /// Stable conversation identity. Absent for a direct request outside a session.
    pub session_id: Option<String>,
    /// Provider route.
    pub provider: String,
    /// Model identity.
    pub model: String,
    /// Explicit input modalities from the agent or raw request. Defaults to adapter capabilities.
    pub input_modalities: Option<Arc<[super::InputModality]>>,
    /// Combined token window selected by the caller. The provider supplies the default.
    pub context_window: Option<u32>,
    /// Sampling and stop controls. Omitted fields request the provider defaults.
    pub sampling: super::Sampling,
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
            invocation: None,
            input_modalities: None,
            context_window: None,
            sampling: Default::default(),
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
    pub(super) binding: Option<Box<super::sources::Binding>>,
    pub(super) tools: Arc<[ToolSchema]>,
    pub(in crate::run_engine::session) definition: Arc<super::Definition>,
    system: Arc<str>,
    pub(super) overlay: Option<Arc<str>>,
    pub(super) image_policy: super::InputPolicy,
    pub(super) document_policy: super::InputPolicy,
    pub(super) target: Option<super::super::commands::Route>,
    pub(super) requested_tokens: Option<u32>,
    format: Option<OutputFormat>,
    pub(in crate::run_engine::session) session_id: Option<String>,
}

impl RequestTemplate {
    pub(super) fn system_for(definition: &super::Definition, overlay: Option<&str>) -> Result<Arc<str>, Error> {
        Ok(JsonSession::compose_system(
            definition.instructions.clone(),
            (definition.mode.name(), definition.can_ask()),
            definition.commentary.name(),
            overlay,
        )?
        .into())
    }

    pub(super) fn replace_system(&mut self, system: Arc<str>) {
        self.system = system;
    }

    /// Prepare fixed instructions once.
    pub fn new(definition: Arc<super::Definition>) -> Result<Self, Error> {
        let system = Self::system_for(&definition, None)?;
        Ok(Self {
            binding: None,
            tools: definition.model_tools()?,
            format: definition.output_format.clone(),
            definition,
            system,
            overlay: None,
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

    /// Effective output cap. No explicit cap by default.
    pub fn max_tokens(&self) -> Option<u32> {
        crate::run_engine::call_config::generation(&self.definition, self.requested_tokens, self.target.is_none()).0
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
            input_modalities: self.definition.input_modalities.clone(),
            context_window: self.definition.context_window,
            sampling: self.definition.sampling.clone(),
            max_tokens,
            reasoning_effort,
            attempts: Default::default(),
            retry_observer: None,
            invocation: self.definition.provider_options.as_ref().map(|options| {
                Arc::new(super::ModelInvocationContext {
                    provider_options: Some(options.clone()),
                    agent_id: Some(self.definition.id.clone()),
                    ..Default::default()
                })
            }),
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
