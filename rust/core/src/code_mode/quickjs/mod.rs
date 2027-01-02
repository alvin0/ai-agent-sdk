//! Shared guest adapter for host-backed QuickJS executors.
//! The prelude contains only guest-side value conversion and the submitted program's globals.
use super::{CodeModeError, CodeModeRequest, program};
use std::num::NonZeroUsize;

/// Default maximum number of UTF-8 bytes across one tool reply.
pub const REPLY_BYTES: u32 = 262_144;
/// Limit the interpreter's native stack to 256 KiB.
pub const STACK_BYTES: usize = 256 * 1024;

/// How a program calls its granted tools.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum QuickJsMode {
    /// Promise-returning tools. The default.
    #[default]
    Async,
    /// Direct tool calls inside a synchronous function body.
    Sync,
}
impl QuickJsMode {
    /// Diagnostic identifier for the selected mode. Defaults to quickjs-async.
    pub fn id(self) -> &'static str {
        match self {
            Self::Async => "quickjs-async",
            Self::Sync => "quickjs-sync",
        }
    }

    /// Guest invocation style. Async tools return promises by default.
    pub fn call_style(self) -> super::CallStyle {
        match self {
            Self::Async => super::CallStyle::Async,
            Self::Sync => super::CallStyle::Direct,
        }
    }

    /// One prelude for both hosts. Never interpolates tool metadata or model input.
    pub fn prelude(self) -> String {
        let (prefix, wait) = if self == Self::Sync {
            ("", "")
        } else {
            ("async ", "await ")
        };
        let console = include_str!("console.js");
        let values = include_str!("values.js");
        let functions = include_str!("bridge.js")
            .replace("$async ", prefix)
            .replace("$await ", wait);
        format!("{console}\n{values}\n{functions}")
    }

    /// Apply source and limit admission before allocating an interpreter.
    pub fn prepare(self, request: &CodeModeRequest) -> Result<String, CodeModeError> {
        request
            .limits
            .check()
            .map_err(|err| CodeModeError::new("INVALID_EXECUTOR_CONFIG", err.message))?;
        request.limits.admit(&request.code).map_err(|_| source_failure())?;
        let body = program::normalize(&request.code, self == Self::Sync, false);
        Ok(format!("(function program() {{\n{body}\n}})()"))
    }

    /// Preserve the original guest diagnostic of the blocking or queued bridge.
    pub fn reply(self, encoded: String, limit: NonZeroUsize) -> Result<String, String> {
        if encoded.len() <= limit.get() {
            return Ok(encoded);
        }
        Err(self.oversized_reply().into())
    }

    pub(super) fn oversized_reply(self) -> &'static str {
        match self {
            Self::Sync => "PROGRAM_REPLY_TOO_LARGE",
            Self::Async => "PROGRAM_REPLY_TOO_LARGE: the reply exceeds the byte limit",
        }
    }
}

/// A wall deadline includes startup and child calls.
pub fn deadline(delay: &str) -> CodeModeError {
    CodeModeError::new("PROGRAM_DEADLINE", format!("the program exceeded {delay}ms"))
}

/// Boundary at which the interpreter reported a failure. A program cannot invent host error codes.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum GuestStage {
    /// Guest API setup and the application's prelude.
    Setup,
    /// Evaluation of a submitted program.
    Program,
    /// Lossless result conversion.
    Projection,
}

impl GuestStage {
    /// Select a public error code from the reported program code or projection diagnostic.
    pub fn code(self, reported: &str) -> &'static str {
        match self {
            Self::Setup => "PRELUDE_FAILED",
            Self::Projection if reported.starts_with("PROGRAM_NO_RESULT") => "PROGRAM_NO_RESULT",
            Self::Projection if reported.starts_with("NON_JSON_VALUE") => "NON_JSON_VALUE",
            Self::Projection if reported.starts_with("PROGRAM_PROJECTION_TOO_LARGE") => "PROGRAM_PROJECTION_TOO_LARGE",
            Self::Program if reported == "PROGRAM_MODULES_UNSUPPORTED" => "PROGRAM_MODULES_UNSUPPORTED",
            Self::Program if reported == "PROGRAM_ASYNC_UNSUPPORTED" => "PROGRAM_ASYNC_UNSUPPORTED",
            _ => "PROGRAM_FAILED",
        }
    }

    /// An unsettled promise without queued jobs or outstanding tool calls.
    pub fn pending(self) -> CodeModeError {
        let code = if self == Self::Setup {
            "PRELUDE_FAILED"
        } else {
            "PROGRAM_PENDING"
        };
        CodeModeError::new(code, "waiting on a promise nothing will settle")
    }
}

pub(crate) fn source_failure() -> CodeModeError {
    CodeModeError::new("PROGRAM_SOURCE_TOO_LARGE", "program source exceeds the byte limit")
}
