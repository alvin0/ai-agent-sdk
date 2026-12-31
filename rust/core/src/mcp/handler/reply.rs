//! Agent adapters return SDK answers. The handler owns MCP wire projection.
use super::{
    AgentReply, McpAgent, McpHandler,
    dispatch::{Invocation, turn},
};
use crate::mcp::{agent_limit_failure, agent_result_fields, request_size_fits, server};
use serde_json::{Value, json};

fn over(value: &Value, limit: u32) -> bool {
    let Ok(length) = u32::try_from(value.to_string().len()) else {
        return true;
    };
    !request_size_fits(f64::from(length), f64::from(limit))
}

fn failure(input: bool, limit: u32) -> Value {
    let (code, msg) = agent_limit_failure(input, f64::from(limit));
    server::failure(code, &msg)
}

impl McpHandler {
    pub(super) async fn run_agent(
        &self,
        agent: &dyn McpAgent,
        call: (String, Value),
        request: Invocation,
    ) -> Result<Value, super::McpError> {
        let (name, args) = call;
        if over(&args, self.options.max_input_bytes) {
            return Ok(failure(true, self.options.max_input_bytes));
        }
        let body = turn(agent, &name, args, request).await?;
        if body.get("failure").is_none()
            && body
                .get("result")
                .is_some_and(|v| over(v, self.options.max_output_bytes))
        {
            return Ok(failure(false, self.options.max_output_bytes));
        }
        Ok(body)
    }
}
impl AgentReply {
    pub(super) fn project(self, session: bool, name: &str, expected: &str) -> Value {
        let (response, conversation_id) = match self {
            Self::WrongSession(actual) => {
                let failure = crate::mcp::exports::wrong_session(name, &actual, expected);
                return server::failure("WRONG_AGENT_SESSION", &failure);
            }
            Self::Answer {
                response,
                conversation_id,
            } => (response, conversation_id),
        };
        let output = if response.text.is_empty() {
            "(empty response)"
        } else {
            &response.text
        };
        let mut data = json!({"text":response.text});
        if let Some(map) = data.as_object_mut() {
            for key in agent_result_fields(session) {
                let value = match *key {
                    "outcome" => json!(response.outcome()),
                    "conversationId" => match &conversation_id {
                        Some(id) => json!(id),
                        None => continue,
                    },
                    "runId" => json!(response.report.run_id),
                    "traceId" => json!(response.report.trace_id),
                    _ => continue,
                };
                map.insert((*key).into(), value);
            }
        }
        json!({"result":{"content":[{"type":"text","text":output}],"structuredContent":data}})
    }
}
