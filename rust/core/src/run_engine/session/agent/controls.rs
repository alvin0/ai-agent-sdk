//! Deep-mode and human input policy for a standalone session.
use super::{Definition, Error, SessionConfig, SessionOptions, ToolSchema};
use crate::run_engine::deep::{self, clarification};
pub use clarification::{
    Choice as UserInputChoice, Question as UserInputQuestion, Request as UserInputRequest,
    RequestId as UserInputRequestId,
    answers::{UserInputAnswer, UserInputDecision, UserInputResponse},
};
pub use deep::Mode as AgentMode;
use std::{sync::Arc, time::Duration};

/// How much progress commentary the model should provide. Defaults to automatic.
#[derive(Clone, Copy, Debug, Default)]
pub enum Commentary {
    /// Let the model decide.
    #[default]
    Auto,
    /// Ask for brief updates only.
    Concise,
    /// Suppress progress updates.
    Off,
}

impl Commentary {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Concise => "concise",
            Self::Off => "off",
        }
    }
}

impl SessionOptions {
    /// Declare whether a broker is installed before opening the session. Off by default.
    pub fn with_user_input(mut self, present: bool) -> Self {
        self.broker = present;
        self
    }
}

impl Definition {
    pub(super) fn can_ask(&self) -> bool {
        self.mode != AgentMode::Basic && self.callbacks.user_input
    }

    pub(super) fn enable_controls(&self, config: &mut SessionConfig) -> Result<(), Error> {
        config.mode = self.mode;
        if self.can_ask() {
            let timeout_ms = self
                .callbacks
                .user_input_timeout
                .as_ref()
                .map(Duration::as_millis)
                .map(u32::try_from)
                .transpose()
                .map_err(|_| Error::config("invalid user input timeout"))?;
            let policy = clarification::Policy { timeout_ms };
            if !policy.valid() {
                return Err(Error::config("invalid user input timeout"));
            }
            config.user_input = Some(policy);
        }
        Ok(())
    }

    pub(in crate::run_engine) fn advertised(&self) -> Result<Arc<[ToolSchema]>, Error> {
        if self.mode == AgentMode::Basic {
            return Ok(self.tools.clone());
        }
        let mut tools = self.tools.to_vec();
        tools.push(control(
            deep::SUBMIT,
            crate::mode::completion_schema::DESCRIPTION,
            crate::mode::completion_schema::PARAMETERS,
        )?);
        if self.can_ask() {
            tools.push(control(
                clarification::ASK,
                clarification::description(self.mode == AgentMode::DeepHumanInLoop),
                clarification::PARAMETERS,
            )?);
        }
        Ok(tools.into())
    }
}

fn control(name: &str, description: &str, parameters: &str) -> Result<ToolSchema, Error> {
    Ok(ToolSchema {
        name: name.into(),
        description: description.into(),
        parameters: serde_json::from_str(parameters).map_err(|error| Error::config(error.to_string()))?,
        timeout: None,
    })
}
