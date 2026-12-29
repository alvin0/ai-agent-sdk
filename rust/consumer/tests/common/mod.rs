use ai_agent_sdk::{Agent, AgentBuilder, Chunk, Finish, ModelRequest};
use serde_json::{Value, json};
use std::error;
pub(super) type Test = Result<(), Box<dyn error::Error>>;
pub(super) const QUESTION: &str = "Weather in Hue?";

pub(super) fn helper() -> AgentBuilder {
    Agent::builder("helper").model("mock", "m-1").instructions("Be short.")
}

pub(super) fn answer() -> Vec<Chunk> {
    vec![
        Chunk::text_start(0),
        Chunk::delta(0, "21 C"),
        Chunk::text_end(0, "21 C"),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

pub(super) fn request_view(request: ModelRequest) -> Value {
    let messages: Vec<_> = request.messages.iter().map(|m| json!([m.role, m.content])).collect();
    json!({
        "provider":request.provider, "model":request.model, "system":request.system,
        "messages":messages, "tools":request.tools, "choice":request.tool_choice
    })
}
