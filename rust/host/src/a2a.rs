//! Streaming and unary A2A JSON-RPC and scoped agent sessions. Requires the companion-a2a feature.
mod server;
use crate::core::a2a::definition::url;
pub use crate::core::a2a::definition::{AgentCardOptions, AgentProvider, SecurityRequirement};
pub use crate::core::a2a::publication::{ArtifactUpdate, TaskArtifact, TaskOutput};
pub use crate::core::a2a::{
    dispose::{DisposeError, DisposeReport, DisposeStatus},
    handler::{AgentMessage, MessageConfiguration, ServerReply},
    list::{ListTasksRequest, TaskPage},
    peer::{A2aError, AgentCard, AgentReply, Interface, LinkOptions, ReplyKind, SendMessage},
    server::ServerOptions,
    tasks::{InMemoryTaskStore, PartContent, Role, ServerCallContext, Task, TaskPart, TaskState, TaskStore},
};
mod client;
pub use crate::core::io::{HttpRequest, HttpResponse};
use crate::evidence;
pub use client::*;
pub use server::{
    AgentExecutor, AgentServer, DefinedAgentExecutor, ServerBody, TaskContext, TaskEvent, TaskPublisher, TaskStream,
};
fn identifier() -> Result<String, A2aError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| A2aError("Could not allocate A2A identifier".into()))?;
    Ok(crate::core::io::uuid_bytes(bytes))
}
