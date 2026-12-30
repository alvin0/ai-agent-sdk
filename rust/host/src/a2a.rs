//! Streaming and unary A2A JSON-RPC and scoped agent sessions. Requires the companion-a2a feature.
mod server;
pub use crate::core::a2a::{
    peer::{A2aError, AgentCard, AgentReply, Interface, LinkOptions, ReplyKind, SendMessage},
    server::ServerOptions,
    tasks::{InMemoryTaskStore, PartContent, ServerCallContext, Task, TaskPart, TaskState, TaskStore},
};
use reqwest::Url;
mod client;
mod evidence;
pub use crate::core::io::{HttpRequest, HttpResponse};
pub use client::*;
pub use server::AgentServer;
fn identifier() -> Result<String, A2aError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| A2aError("Could not allocate A2A identifier".into()))?;
    Ok(crate::core::io::uuid_bytes(bytes))
}
fn url(options: &LinkOptions, value: &str, label: &str) -> Result<Url, A2aError> {
    let url = Url::parse(value).map_err(|_| A2aError(format!("Invalid A2A {label} URL")))?;
    let credentials = !url.username().is_empty() || url.password().is_some();
    let origin = url.origin().ascii_serialization();
    options.admit(
        label,
        (url.scheme(), url.host_str().unwrap_or_default()),
        (origin, credentials),
    )?;
    Ok(url)
}
