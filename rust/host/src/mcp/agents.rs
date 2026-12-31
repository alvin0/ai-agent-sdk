//! Session factories and approval brokers remain ordinary Rust callbacks.
use super::{AgentReply, McpAgent, McpAgentSessionContext, McpApprovals, McpError, McpFuture};
use crate::{ApprovalBroker, ApprovalDecision, ApprovalRequest, Error, Session, ToolReview};
use std::sync::Arc;
use tokio::sync::Mutex;

impl McpApprovals for ApprovalBroker {
    fn request(&self, review: ToolReview, reason: Option<String>) -> McpFuture<'_, ApprovalDecision> {
        let pending = ApprovalRequest::new(review).map(|v| {
            self.request(match reason {
                Some(text) => v.reason(text),
                None => v,
            })
        });
        Box::pin(async move {
            let answer = pending.map_err(failed)?;
            answer.await.map_err(failed)
        })
    }
}

fn failed(error: Error) -> McpError {
    McpError::new(error.to_string())
}

/// A session returned by the factory. The conversation id defaults to the caller's id.
#[derive(Clone)]
pub struct McpConversation {
    session: Arc<Mutex<Session>>,
    id: Option<String>,
}
impl From<Session> for McpConversation {
    fn from(session: Session) -> Self {
        Self {
            session: Arc::new(Mutex::new(session)),
            id: None,
        }
    }
}
impl McpConversation {
    /// Report the id assigned by the factory, for example when starting a new session.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
}

type Factory = dyn Fn(McpAgentSessionContext) -> McpFuture<'static, McpConversation> + Send + Sync;
/// Host one session factory or a one-shot agent. Clones of a conversation serialize access.
pub struct McpSessionAgent {
    id: String,
    description: Option<String>,
    session: bool,
    factory: Box<Factory>,
}
impl McpSessionAgent {
    /// Export an SDK session factory. Return a Session or reuse a cloned McpConversation.
    pub fn new<F, Fut, S>(id: impl Into<String>, create: F) -> Self
    where
        F: Fn(McpAgentSessionContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<S, Error>> + Send + 'static,
        S: Into<McpConversation> + 'static,
    {
        Self {
            id: id.into(),
            session: true,
            description: None,
            factory: Box::new(move |info| {
                let work = create(info);
                Box::pin(async move { work.await.map(Into::into).map_err(failed) })
            }),
        }
    }
    /// Open a fresh session for every invocation. Only the input is accepted.
    pub fn one_shot(runtime: crate::Runtime, agent: crate::Agent) -> Self {
        let id = agent.definition().id.clone();
        let mut port = Self::new(id, move |_| {
            let session = runtime.session(&agent).open();
            async move { session }
        });
        port.session = false;
        port
    }
    /// Replace the default MCP description generated from the agent or export name.
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }
}

impl McpAgent for McpSessionAgent {
    fn id(&self) -> &str {
        &self.id
    }
    fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
    fn session(&self) -> bool {
        self.session
    }
    fn run(&self, context: McpAgentSessionContext, input: String) -> McpFuture<'_, AgentReply> {
        Box::pin(async move {
            let cancel = context.cancel.clone();
            let conversation_id = context.conversation_id.clone();
            let conversation = (self.factory)(context).await?;
            let mut session = conversation.session.lock().await;
            let snapshot = session.snapshot().map_err(failed)?;
            if snapshot.agent_id() != self.id {
                return Ok(AgentReply::WrongSession(snapshot.agent_id().into()));
            }
            drop(snapshot);
            let response = session.run_with_cancel(input, cancel).await.map_err(failed)?;
            Ok(AgentReply::Answer {
                response: Box::new(response),
                conversation_id: conversation.id.or(conversation_id),
            })
        })
    }
}
