//! Translate the team transport port to the same operation as a direct send.
use super::{AgentLink, AgentReply, SendMessage};
use crate::Error;
use crate::team::{LinkedAgentResult, LinkedAgentSendInput, LinkedAgentTransport};

impl LinkedAgentTransport for AgentLink {
    fn protocol(&self) -> &str {
        self.protocol()
    }
    fn agent_id(&self) -> &str {
        self.agent_id()
    }
    async fn send(&mut self, input: LinkedAgentSendInput) -> Result<LinkedAgentResult, Error> {
        let mut request = SendMessage::text(&input.team_id, &input.sender, &input.message_id, "");
        request.sender_agent_id = Some(input.sender_agent_id);
        request.blocks(input.content).map_err(|error| Error::tool(error.0))?;
        let options = RequestOptions {
            signal: input.signal,
            logger: input.logger,
            ..Default::default()
        };
        let reply = self
            .send_with_options(request, options)
            .await
            .map_err(|error| Error::tool(error.0))?;
        Ok(linked(reply))
    }
}

fn linked(reply: AgentReply) -> LinkedAgentResult {
    let context = reply.context_id.unwrap_or_default();
    let Some(id) = reply.task_id else {
        return LinkedAgentResult::message(context, reply.text);
    };
    let task = LinkedAgentResult::task(context, id, reply.text, reply.succeeded);
    if let Some(state) = reply.state.and_then(|state| serde_json::to_value(state).ok())
        && let Some(name) = state.as_str()
    {
        return task.state(name);
    }
    task
}

use super::{LinkBuilder, RequestOptions, UnlinkReport, UnlinkStatus, evidence};
use crate::{
    IntegrationStatus, Team,
    team::{LinkAgentOptions, LinkedAgent},
};

/// A peer registration. All removal calls share the first outcome.
pub struct A2aRegistration {
    member: LinkedAgent,
    observer: evidence::Observer,
    status: tokio::sync::Mutex<Option<UnlinkStatus>>,
}
impl A2aRegistration {
    /// Access the team member for metadata and availability.
    pub fn member(&self) -> &LinkedAgent {
        &self.member
    }
    /// Remove once. Only the initiating call can return the team error.
    pub async fn unlink(&self) -> Result<(), Error> {
        self.remove().await.1
    }
    /// Return the original result, suppressing private failure information.
    pub async fn unlink_with_report(&self) -> UnlinkReport {
        self.remove().await.0
    }
    async fn remove(&self) -> (UnlinkReport, Result<(), Error>) {
        let mut prior = self.status.lock().await;
        if let Some(outcome) = *prior {
            return (outcome.report(true), Ok(()));
        }
        let op = self.observer.begin("a2a-client-link", &["unlink"]);
        let result = self.member.unlink().await;
        let status = if result.is_ok() {
            UnlinkStatus::Unlinked
        } else {
            UnlinkStatus::Failed
        };
        *prior = Some(status);
        op.finish(outcome(&result));
        (status.report(false), result)
    }
}
fn outcome<T>(result: &Result<T, Error>) -> IntegrationStatus {
    if result.is_ok() {
        IntegrationStatus::Success
    } else {
        IntegrationStatus::Error
    }
}
impl LinkBuilder {
    /// Discover and register a peer with no description.
    pub async fn link(self, team: &Team, name: impl Into<String>) -> Result<A2aRegistration, Error> {
        self.link_with_description(team, name, None).await
    }

    /// Register a peer with an optional roster description and a shared unlink handle.
    pub async fn link_with_description(
        self,
        team: &Team,
        name: impl Into<String>,
        description: Option<String>,
    ) -> Result<A2aRegistration, Error> {
        let observer = self.events.scoped(self.logger.clone());
        let operation = observer.begin("a2a-client-link", &["link"]);
        let result = async {
            let link = self.connect().await.map_err(|e| Error::tool(e.0))?;
            let mut options = LinkAgentOptions::new(name, link);
            options.description = description;
            let member = team.link_agent(options).await?;
            Ok(A2aRegistration {
                member,
                observer,
                status: Default::default(),
            })
        }
        .await;
        operation.finish(outcome(&result));
        result
    }
}
