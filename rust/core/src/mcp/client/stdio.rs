//! Stdio admission, framing, and safe evidence for connection failures.
use super::{McpError, Rpc};
use crate::node::mcp_client;
use serde_json::Value;
use std::fmt;

/// Transport setup failure. Only the evidence contains support-safe data.
#[derive(Debug)]
#[non_exhaustive]
pub struct StdioStartupError {
    /// MCP_CONNECT_FAILED for process and protocol failures.
    pub code: String,
    /// Phase reported by the connection supervisor.
    pub stage: &'static str,
    /// Support evidence without the process name, arguments or environment.
    pub failure: Value,
    cause: McpError,
}

impl StdioStartupError {
    /// Attach the current connection state without copying process details into evidence.
    pub fn from_cause(cause: McpError, connecting: bool) -> Self {
        let (stage, failure) = mcp_client::startup_failure(connecting.then_some("connecting"));
        let code = failure
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        Self {
            stage,
            code,
            failure,
            cause,
        }
    }
}

impl fmt::Display for StdioStartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.failure.get("message").and_then(Value::as_str).unwrap_or_default())
    }
}

impl std::error::Error for StdioStartupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}

/// An executable name validated before spawning the client.
pub struct Program(String);

impl Program {
    /// Reject commands made entirely of ECMAScript whitespace.
    pub fn new(command: String) -> Result<Self, McpError> {
        mcp_client::validate_command(&command).map_err(McpError::fault)?;
        Ok(Self(command))
    }
    /// Return the original command without trimming or shell expansion.
    pub fn command(&self) -> &str {
        &self.0
    }
}

/// Maximum buffered bytes in the default stdio transport.
pub const BUFFER_BYTES: u32 = 10 * 1024 * 1024;

/// One newline-delimited request and whether it requires a reply.
pub struct Line {
    /// Bytes including the final newline.
    pub bytes: Vec<u8>,
    /// Notifications have no matching reply.
    pub expects_reply: bool,
}

impl Line {
    /// Frame a single message for a child process.
    pub fn encode(rpc: Rpc) -> Result<Self, McpError> {
        Self::frame(&rpc)
    }

    /// Encode a borrowed request, including the line terminator.
    pub fn frame(rpc: &Rpc) -> Result<Self, McpError> {
        let mut bytes = serde_json::to_vec(&rpc.message).map_err(|_| McpError::new("Invalid stdio request"))?;
        bytes.push(b'\n');
        Ok(Self {
            bytes,
            expects_reply: rpc.message.get("id").is_some(),
        })
    }

    /// Parse one bounded frame. Ignore non-JSON logging lines and peer notifications.
    pub fn decode(bytes: &[u8], max: u32) -> Result<Option<Value>, McpError> {
        let Some(message) = Self::parse(bytes, max)? else {
            return Ok(None);
        };
        if message.get("id").is_none() && message.get("method").is_some() {
            return Ok(None);
        }
        Ok(Some(message))
    }

    pub(in crate::mcp) fn parse(bytes: &[u8], max: u32) -> Result<Option<Value>, McpError> {
        if bytes.len() > usize::try_from(max).unwrap_or(usize::MAX) {
            return Err(McpError::new(format!(
                "ReadBuffer exceeded maximum size of {max} bytes"
            )));
        }
        if bytes.last() != Some(&b'\n') {
            return Err(McpError::new("MCP process closed the response stream"));
        }
        let Ok(message) = serde_json::from_slice::<Value>(bytes) else {
            return Ok(None);
        };
        Ok(Some(message))
    }
}
