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
        let observer = self.events.scoped(input.logger);
        let reply = self
            .execute(request, &observer, Some(&input.signal))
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
