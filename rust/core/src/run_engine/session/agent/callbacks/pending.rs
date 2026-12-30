//! Shared ordering, identity and withdrawal of application requests.
use super::super::Error;
use super::ToolReview;

/// Approval asked for by an interceptor.
pub struct Approval {
    /// The originating run. Absent for an unscoped request.
    pub run_id: Option<String>,
    /// The session that owns this call. Absent for a direct tool invocation.
    pub conversation_id: Option<String>,
    /// Stable ID of this request.
    pub id: String,
    /// Call under review.
    pub call: ToolReview,
    /// Reason given to the approval broker.
    pub reason: Option<String>,
}

/// Application response to an approval request.
pub enum ApprovalAnswer {
    /// Reject without overriding the original reason.
    Decline,
    /// Run the tool body.
    Allow,
    /// Report a denial to the model.
    Deny(String),
    /// Withdraw the request and stop.
    Abort(String),
}

use crate::tool::approval::admit;
use std::sync::Arc;

/// A request whose ownership passes to the broker at registration.
pub trait Request {
    /// Unique request identity, distinct from the model's call ID.
    fn id(&self) -> &str;
    /// Owning run, if available.
    fn run_id(&self) -> Option<&str>;
    /// Owning session, if available.
    fn conversation_id(&self) -> Option<&str>;
    /// Whether the run has already been withdrawn.
    fn cancelled(&self) -> bool;
}

/// Which outstanding requests a cancellation affects.
pub enum Scope<'a> {
    /// Cancel only this run.
    Run(&'a str),
    /// Cancel all runs in this conversation.
    Session(&'a str),
    /// Cancel all outstanding requests.
    All,
}

impl Scope<'_> {
    fn includes(&self, request: &impl Request) -> bool {
        match self {
            Self::Run(run) => request.run_id() == Some(*run),
            Self::Session(id) => request.conversation_id() == Some(*id),
            Self::All => true,
        }
    }
}

/// The publication order and pending limit, independent of the host's wake mechanism.
pub struct Waiting<R, Wake> {
    name: &'static str,
    limit: u64,
    entries: Vec<(Arc<R>, Wake)>,
}

impl<R: Request, Wake> Waiting<R, Wake> {
    /// Create an empty queue with the default pending limit.
    pub fn standard(name: &'static str) -> Self {
        Self {
            name,
            limit: u64::from(crate::tool::approval::DEFAULT_PENDING),
            entries: Vec::new(),
        }
    }

    /// Stop waiting when a run drops the future. Never displace a new request with a recycled ID.
    pub fn forget(&mut self, original: &Arc<R>) {
        self.entries.retain(|(request, _)| !Arc::ptr_eq(original, request));
    }

    /// Create an empty queue. The default pending limit is 1,024.
    pub fn new(name: &'static str, limit: Option<u64>) -> Result<Self, Error> {
        let limit = crate::tool::approval::pending_limit(name, limit).map_err(Error::config)?;
        Ok(Self {
            name,
            limit,
            entries: Vec::new(),
        })
    }

    /// Register before notifying listeners. A cancelled request is never published.
    pub fn register(&mut self, request: Arc<R>, wake: Wake) -> Result<bool, Error> {
        self.withdraw_cancelled();
        let accepted = admit::<Error>(
            (true, self.limit),
            || Ok(request.cancelled()),
            || Ok(self.find(request.id()).map(|_| request.id().into())),
            || Ok(u64::try_from(self.entries.len()).unwrap_or(u64::MAX)),
        )?
        .map_err(|e| Error::host(e.message(self.name)))?;
        if accepted {
            self.entries.push((request, wake));
        }
        Ok(accepted)
    }

    // Cancellation can precede the first poll of the answer future.
    fn withdraw_cancelled(&mut self) {
        self.entries.retain(|(request, _)| !request.cancelled());
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.entries.iter().position(|(req, _)| req.id() == id)
    }

    /// Immutable snapshot in publication order.
    pub fn pending(&mut self) -> Vec<Arc<R>> {
        self.withdraw_cancelled();
        self.entries.iter().map(|(r, _)| Arc::clone(r)).collect()
    }

    /// Detach before delivering an answer, even when listeners answer synchronously.
    pub fn resolve(&mut self, id: &str) -> Option<Wake> {
        self.withdraw_cancelled();
        let pos = self.find(id)?;
        Some(self.entries.remove(pos).1)
    }

    /// Remove cancelled requests in publication order. Other runs keep their places.
    pub fn abort(&mut self, scope: Scope<'_>) -> Vec<Wake> {
        self.entries
            .extract_if(.., |(req, _)| scope.includes(req.as_ref()))
            .map(|(_, wake)| wake)
            .collect()
    }
}

impl Request for Approval {
    fn id(&self) -> &str {
        &self.id
    }
    fn run_id(&self) -> Option<&str> {
        self.run_id.as_deref()
    }
    fn conversation_id(&self) -> Option<&str> {
        self.conversation_id.as_deref()
    }
    fn cancelled(&self) -> bool {
        self.call.context.cancel.reason().is_some()
    }
}

/// Decision stored for a single request. Never authorizes a subsequent call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    /// Admit this call.
    Allow,
    /// Send the denial reason back to the model.
    Deny,
    /// Withdraw the turn.
    Abort,
}

impl ApprovalDecision {
    /// Convert to the session's typed broker receipt.
    pub fn answer(self) -> super::ApprovalAnswer {
        match self {
            Self::Allow => super::ApprovalAnswer::Allow,
            Self::Deny => super::ApprovalAnswer::Decline,
            Self::Abort => super::ApprovalAnswer::Abort(String::new()),
        }
    }
}

impl Approval {
    /// Original model-issued identity. Use id instead when resolving a request.
    pub fn provider_call_id(&self) -> &str {
        &self.call.context.call_id
    }
}

impl super::super::RequestTemplate {
    /// Opaque session identity used to withdraw pending requests. Absent on a detached template.
    pub fn conversation_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }
}

impl super::Completion {
    /// Submit a broker response or retain the storage failure as a failed turn.
    pub fn broker_reply(id: super::EffectId, result: Result<super::ApprovalAnswer, Error>) -> Result<Self, Error> {
        result
            .map(|answer| Self::approved(id, answer))
            .map_err(|error| Error::Tool {
                code: "AGENT_RUN_FAILED".into(),
                message: error.to_string(),
            })
    }
}

use super::super::controls::{UserInputDecision, UserInputRequest};

impl Request for UserInputRequest {
    fn id(&self) -> &str {
        self.request_id.as_str()
    }
    fn run_id(&self) -> Option<&str> {
        None
    }
    fn conversation_id(&self) -> Option<&str> {
        None
    }
    fn cancelled(&self) -> bool {
        false
    }
}

impl<Wake> Waiting<UserInputRequest, Wake> {
    /// Detach one question only if its answer matches every requested id. Invalid replies leave it open.
    pub fn take_answer(&mut self, id: &str, reply: &UserInputDecision) -> Option<Wake> {
        let slot = self.find(id)?;
        if let UserInputDecision::Answered(answer) = reply {
            let (request, _) = self.entries.get(slot)?;
            let ids = request
                .questions
                .iter()
                .map(|question| question.id.as_str())
                .collect::<Vec<_>>();
            if crate::mode::user_input::response_problem(&ids, &serde_json::json!(answer)).is_some() {
                return None;
            }
        }
        Some(self.entries.remove(slot).1)
    }
}
