//! Dispatch controls for SDK tools and exported sessions.
use super::{
    Entry, McpHandler, Target,
    ports::{Era, McpAgent, McpAgentSessionContext, McpRequestAuthInfo},
};
use crate::{
    mcp::{exports, server},
    run_engine::agent::{Tool, ToolContext, ToolDecision, ToolReview, pending::ApprovalDecision},
};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) struct Invocation {
    pub context: ToolContext,
    pub auth: Option<Arc<McpRequestAuthInfo>>,
    pub era: Era,
}

pub(super) async fn turn(
    agent: &dyn McpAgent,
    name: &str,
    args: Value,
    request: Invocation,
) -> Result<Value, super::McpError> {
    let (input, conversation_id) = match exports::arguments(&args, agent.session()) {
        Ok(fields) => fields,
        Err(err) => {
            let message = format!("Input validation error: Invalid arguments for tool {name}: {err}");
            return Ok(json!({"result":{"content":[{"type":"text","text":message}],"isError":true}}));
        }
    };
    let context = McpAgentSessionContext {
        conversation_id,
        auth: request.auth,
        era: request.era,
        request_id: request.context.call_id,
        cancel: request.context.cancel,
    };
    let reply = agent.run(context, input).await?;
    Ok(reply.project(agent.session(), name, agent.id()))
}

fn reject(reason: &str) -> Value {
    server::failure("TOOL_DENIED", reason)
}
fn invalid() -> Value {
    server::failure("INVALID_ARGUMENTS", "Invalid tool arguments")
}

impl McpHandler {
    pub(super) fn insert(&mut self, schema: super::ToolSchema, target: Target) -> Result<(), super::McpError> {
        use super::McpError;
        use exports::Limit;
        let count = self.entries.len().saturating_add(1);
        if Limit::Count.exceeded(count, u32_to_size(self.options.max_exports)) {
            return Err(McpError::new(Limit::Count.message(self.options.max_exports)));
        }
        if self.entries.iter().any(|e| e.schema.name == schema.name) {
            return Err(McpError::new(exports::duplicate(&schema.name)));
        }
        let entry = Entry { schema, target };
        let max = self.options.max_definition_bytes;
        let bytes = definition_bytes(self.entries.iter().chain(std::iter::once(&entry)));
        if Limit::Definitions.exceeded(bytes, u32_to_size(max)) {
            return Err(McpError::new(Limit::Definitions.message(max)));
        }
        self.entries.push(entry);
        Ok(())
    }

    async fn approved(&self, review: ToolReview, reason: Option<String>) -> Result<(), Value> {
        let Some(broker) = &self.approvals else {
            return Err(reject(
                reason.as_deref().unwrap_or(crate::permission::grant::NO_APPROVER),
            ));
        };
        match broker.request(review, reason.clone()).await {
            Ok(ApprovalDecision::Allow) => Ok(()),
            Ok(ApprovalDecision::Deny) => Err(reject(
                reason
                    .as_deref()
                    .unwrap_or_else(|| crate::permission::grant::denied_by_hook(false)),
            )),
            Ok(ApprovalDecision::Abort) => Err(server::failure("ABORTED", "Tool call cancelled")),
            Err(_) => Err(server::failure("TOOL_ERROR", "Tool execution failed")),
        }
    }

    pub(super) async fn execute(&self, tool: &dyn Tool, mut review: ToolReview) -> Result<Value, Value> {
        let prepare = |input: &ToolReview| {
            tool.prepare(input.args.clone(), input.context.clone())
                .map_err(|_| invalid())
        };
        let mut work = prepare(&review)?;
        for callback in &self.review {
            match callback(review.clone()).await {
                ToolDecision::Continue => continue,
                ToolDecision::Allow => break,
                ToolDecision::Deny(message) => return Err(reject(&message)),
                ToolDecision::ContinueWith(next) => {
                    review.args = next;
                    work = prepare(&review)?;
                }
                ToolDecision::Replace(next) => {
                    review.args = next;
                    work = prepare(&review)?;
                    break;
                }
                ToolDecision::RequestApproval => {
                    self.approved(review.clone(), None).await?;
                    break;
                }
                ToolDecision::Ask(reason) => {
                    self.approved(review.clone(), Some(reason)).await?;
                    break;
                }
            }
        }
        if review.context.cancel.reason().is_some() {
            return Err(server::failure("ABORTED", "Tool call cancelled"));
        }
        work.body
            .await
            .map_err(|_| server::failure("TOOL_ERROR", "Tool execution failed"))
    }
}
fn u32_to_size(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
fn definition_bytes<'a>(entries: impl Iterator<Item = &'a Entry>) -> usize {
    let mut tools = Vec::new();
    let mut sessions = Vec::new();
    let mut runtime = Vec::new();
    for entry in entries {
        let name = &entry.schema.name;
        match &entry.target {
            Target::Tool(_) => tools.push(&entry.schema),
            Target::Agent(agent) if agent.session() => {
                let mut description = json!({"name":name,"agentId":agent.id()});
                if let (Some(map), Some(text)) = (description.as_object_mut(), agent.description()) {
                    map.insert("description".into(), json!(text));
                }
                sessions.push(description);
            }
            Target::Agent(_) => runtime.push(json!({"name":name})),
        }
    }
    json!([tools, sessions, runtime]).to_string().len()
}
