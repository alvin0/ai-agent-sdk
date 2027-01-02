//! A reusable agent bound to the provider and cancellation scope of one runtime.
use super::{Agent, AgentBuilder, Session, SessionBuilder};
use crate::{CapabilityIdentityConflict, Error, Response, Runtime, SessionSnapshot, UserInput, runtime::ModelTarget};
use std::fmt;

/// One owned stream, driven only while `next` or `finish` is polled.
pub use super::team::AgentTeamRun as RuntimeAgentRun;

/// Failure before a runtime agent can open a session.
#[derive(Debug)]
pub enum RuntimeAgentError {
    /// Two declarations in the same namespace. Neither name is retained.
    Conflict(CapabilityIdentityConflict),
    /// A definition, route or policy is invalid.
    Definition(Error),
}

impl fmt::Display for RuntimeAgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict(error) => error.fmt(f),
            Self::Definition(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for RuntimeAgentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(match self {
            Self::Conflict(error) => error,
            Self::Definition(error) => error,
        })
    }
}

/// Each invocation opens a separate conversation. Explicit sessions retain their own histories.
#[derive(Clone)]
pub struct RuntimeAgent {
    runtime: Runtime,
    agent: Agent,
}

pub(super) enum Selection {
    Default,
    Provider,
    Explicit,
}

impl AgentBuilder {
    /// Request this provider's configured model when binding to a runtime.
    /// Omit both provider and model to use the runtime default.
    pub fn provider(mut self, route: impl Into<String>) -> Self {
        self.selection = Selection::Provider;
        self.definition.provider = route.into();
        self.definition.model.clear();
        self
    }
}

impl Runtime {
    /// Bind a definition to the runtime, checking conflicts before installing any resources.
    pub fn agent(&self, mut builder: AgentBuilder) -> Result<RuntimeAgent, RuntimeAgentError> {
        let definition = &mut builder.definition;
        let (route, id) = match builder.selection {
            Selection::Default => (None, None),
            Selection::Provider => (Some(definition.provider.as_str()), None),
            Selection::Explicit => (Some(definition.provider.as_str()), Some(definition.model.as_str())),
        };
        let target = self.agent_target(route, id).map_err(RuntimeAgentError::Definition)?;
        definition.provider = target.provider;
        definition.model = target.id;
        builder
            .bind_tools(self.program_default())
            .map_err(RuntimeAgentError::Definition)?;
        builder
            .definition
            .check_identities([])
            .map_err(RuntimeAgentError::Conflict)?;
        let agent = builder.finish().map_err(RuntimeAgentError::Definition)?;
        Ok(RuntimeAgent {
            runtime: self.clone(),
            agent,
        })
    }
}

impl RuntimeAgent {
    /// The bound public route and model. Invocation overrides leave this default unchanged.
    pub fn model(&self) -> ModelTarget {
        let definition = self.agent.definition();
        ModelTarget::new(&definition.provider, &definition.model)
    }

    /// Configure an isolated session, initially using this definition's defaults.
    pub fn session(&self) -> SessionBuilder {
        self.runtime.session(&self.agent)
    }

    /// Start an empty conversation, using this definition's defaults.
    pub fn create_session(&self) -> Result<Session, Error> {
        self.session().open()
    }

    /// Restore a snapshot owned by this agent. Provider handles come from this runtime.
    pub fn resume_session(&self, snapshot: SessionSnapshot) -> Result<Session, Error> {
        self.session().restore(snapshot)
    }

    /// Generate a single response and close its conversation.
    pub async fn generate(&self, input: impl Into<UserInput>) -> Result<Response, Error> {
        let mut session = self.create_session()?;
        let reply = session.run(input).await;
        let closed = session.close().await;
        let reply = reply?;
        closed?;
        Ok(reply)
    }

    /// Open a pull-driven invocation. Dropping it interrupts the request without starting a background task.
    pub fn stream(&self, input: impl Into<UserInput>) -> Result<RuntimeAgentRun, Error> {
        Ok(RuntimeAgentRun::one_shot(self.create_session()?, input.into()))
    }
}
