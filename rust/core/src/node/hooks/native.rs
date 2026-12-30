//! Admission, wire data and response policy shared with the remote hook adapters.
use super::{command, limits, map, transport, wire};
use crate::run_engine::agent::{Error, HookEvent, HookInput, HookOutput};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};

pub mod settings;
pub use super::transport::Response;

/// One diagnostic from settings or a handler. A direct handler has no file.
#[derive(Clone, Debug, Deserialize)]
pub struct HookDiagnostic {
    /// Explanation of the issue.
    pub message: String,
    /// Lifecycle point, when known.
    pub event: Option<String>,
    /// Source file for a configured registration.
    pub file: Option<String>,
    /// Unknown field, if any.
    pub key: Option<String>,
}

/// Bounds for a single transport. Defaults to 60 seconds and one MiB per output.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bounds {
    /// Deadline measured from launch. Omitted for the default.
    pub timeout: Option<Duration>,
    /// Maximum retained bytes per output. Omitted for the default.
    pub bytes: Option<u64>,
}

fn bound(name: &str, value: Option<u64>) -> Result<u64, Error> {
    let input = value.map_or_else(|| json!({}), |limit| json!({"limit":limit}));
    let result = limits(name, &input);
    checked(&result)?;
    result.as_u64().ok_or_else(|| Error::host("invalid hook limit"))
}

fn checked(value: &Value) -> Result<(), Error> {
    if let Some(message) = value.get("hookError").and_then(Value::as_str) {
        Err(Error::host(message))
    } else {
        Ok(())
    }
}

impl Bounds {
    /// Validate limits before acquiring a transport.
    pub fn resolve(self) -> Result<(Duration, u64), Error> {
        let millis = self
            .timeout
            .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX));
        Ok((
            Duration::from_millis(bound("timeout", millis)?),
            bound("maxBytes", self.bytes)?,
        ))
    }
}

/// The project-relative input to a hook, formatted once per invocation.
pub struct Payload {
    event: &'static str,
    /// UTF-8 wire payload including the resolved project directory.
    pub text: String,
}

impl Payload {
    /// Encode the same event fields as the TypeScript wire protocol.
    pub fn new(input: &HookInput, cwd: &str) -> Self {
        let event = input.event.name();
        let mut fields = json!({"hookEventName":event});
        if let Some(id) = &input.conversation_id {
            super::put(&mut fields, "conversationId", json!(id));
        }
        if let Some(id) = &input.run_id {
            super::put(&mut fields, "runId", json!(id));
        }
        match input.event {
            HookEvent::SessionStart => super::put(&mut fields, "source", json!(input.subject)),
            HookEvent::UserPromptSubmit => super::put(&mut fields, "prompt", json!(input.prompt)),
            HookEvent::Stop => {
                if let Some(last) = &input.last_assistant_message {
                    super::put(&mut fields, "lastAssistantMessage", json!(last));
                }
            }
        }
        let text = wire(&json!({"fields":fields,"cwd":cwd})).to_string();
        Self { event, text }
    }

    /// Decide the outcome after draining both streams.
    pub fn completed(
        &self,
        result: Capture,
        limit: u64,
        report: impl FnMut(HookDiagnostic),
    ) -> Result<HookOutput, Error> {
        let overflow = |bytes: &[u8]| u64::try_from(bytes.len()).is_ok_and(|count| count > limit);
        let stdout = overflow(&result.stdout);
        let stderr = overflow(&result.stderr);
        checked(&transport::capture(
            &json!({"code":result.code,"childSignal":result.signal,
            "stdout":stdout,"stderr":stderr,"limit":limit}),
        ))?;
        let decode = |bytes: &[u8], overflow| {
            let size = usize::try_from(limit).unwrap_or(usize::MAX);
            command::decode_capture(bytes.get(..size).unwrap_or(bytes), overflow)
        };
        let answer = transport::command_output(&json!({
            "event":self.event,"code":result.code,"stdout":decode(&result.stdout,stdout),
            "stderr":decode(&result.stderr,stderr)
        }));
        checked(&answer)?;
        if let Some(value) = answer.get("output") {
            return self.output(value, report);
        }
        HookOutput::mapped(answer.get("value").cloned().unwrap_or(Value::Null))
    }

    pub(super) fn output(&self, value: &Value, mut report: impl FnMut(HookDiagnostic)) -> Result<HookOutput, Error> {
        if value.is_null() {
            return Ok(HookOutput::default());
        }
        let mapped = map(self.event, value, &mut |_, value| {
            if let Ok(warning) = serde_json::from_value(value) {
                report(warning);
            }
            Ok(Value::Null)
        })
        .map_err(failure)?;
        HookOutput::mapped(mapped)
    }
}

pub(super) fn failure(value: Value) -> Error {
    Error::host(value.get("message").and_then(Value::as_str).unwrap_or("Hook failed"))
}

/// A subprocess exit and the bounded prefix of each pipe, including one overflow byte when present.
pub struct Capture {
    /// Numeric exit code when the process exited normally.
    pub code: Option<i32>,
    /// OS signal name for abnormal termination, if available.
    pub signal: Option<String>,
    /// Retained standard output.
    pub stdout: Vec<u8>,
    /// Retained standard error.
    pub stderr: Vec<u8>,
}

/// Command line after platform and shell expansion.
#[derive(Deserialize)]
pub struct Invocation {
    /// Executable for the process effect.
    pub command: String,
    /// Direct arguments, in order.
    pub args: Vec<String>,
    /// Use the platform shell when explicitly requested.
    pub shell: bool,
}

/// Optional interpreter. Without a shell, command and arguments are passed directly.
#[derive(Clone, Copy, Debug)]
pub enum Shell {
    /// Select the platform shell.
    Platform,
    /// Use Bash.
    Bash,
    /// Use PowerShell.
    PowerShell,
}

impl Invocation {
    /// Resolve an optional command interpreter. Direct execution is the default.
    pub fn new(command: &str, args: &[String], shell: Option<Shell>, windows: bool) -> Result<Self, Error> {
        let shell = match shell {
            Some(Shell::Platform) => json!(true),
            Some(Shell::Bash) => json!("bash"),
            Some(Shell::PowerShell) => json!("powershell"),
            None => Value::Null,
        };
        let value = transport::invocation(&json!({"command":command,"args":args,"shell":shell,"windows":windows}));
        serde_json::from_value(value).map_err(|err| Error::config(err.to_string()))
    }
}

/// Headers for a single HTTP action. No environment variables are expanded by default.
#[derive(Clone, Default)]
pub struct Headers {
    /// Literal names and value templates.
    pub values: BTreeMap<String, String>,
    /// Names allowed to expand.
    pub allow: Vec<String>,
    /// Expand the project directory for an explicit settings file.
    pub expand: bool,
}

impl Headers {
    /// Look up only permitted environment variables, then apply the required media type.
    pub fn resolve(
        &self,
        cwd: &str,
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> Result<Vec<(String, String)>, Error> {
        let input = json!({"headers":self.values,"cwd":cwd,"allowed":self.allow,"expand":self.expand});
        let values = transport::headers(&input, &mut |_, name| Ok(json!(name.as_str().and_then(&mut lookup))))
            .map_err(failure)?;
        let mut pairs: Vec<(String, String)> =
            serde_json::from_value(values).map_err(|err| Error::host(err.to_string()))?;
        let (name, value) = super::HTTP_MEDIA_TYPE;
        pairs.push((name.into(), value.into()));
        Ok(pairs)
    }
}

/// Effect responsible for an interrupted hook.
#[derive(Clone, Copy)]
pub enum TransportKind {
    /// Local process.
    Command,
    /// Outbound POST.
    Http,
}

impl TransportKind {
    /// Report the elapsed transport deadline.
    pub fn timeout(self, time: Duration) -> Error {
        match self {
            Self::Command => Error::host(command::timeout_message(time.as_secs_f64() * 1000.0)),
            Self::Http => Error::host(super::http_timeout(u64::try_from(time.as_millis()).unwrap_or(u64::MAX))),
        }
    }
    /// Report an aborted transport.
    pub fn aborted(self) -> Error {
        match self {
            Self::Command => Error::host(super::COMMAND_ABORTED),
            Self::Http => Error::host(super::HTTP_ABORTED),
        }
    }
    /// Report an unsuccessful process or network effect.
    pub fn failed(self) -> Error {
        match self {
            Self::Command => Error::host(super::COMMAND_FAILED),
            Self::Http => Error::host(super::HTTP_FAILED),
        }
    }
}
