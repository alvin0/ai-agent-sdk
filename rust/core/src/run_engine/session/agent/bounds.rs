//! Defaults and direct-turn controls shared by all typed hosts.
use super::{BudgetTrigger, EndReason, Error, Limits, RequestTemplate, UserMessage};
use crate::{
    model::Message,
    run_engine::{Completion, EffectId, Reason, protocol::Proposed},
};
use std::sync::Arc;

/// A limit whose automatic setting removes an explicit ceiling. Omission on a session inherits the agent setting.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum AutoLimit {
    /// No ceiling on regular steps.
    Steps,
    /// No maximum total tokens.
    TotalTokens,
    /// No maximum number of chargeable calls.
    ToolCalls,
    /// No overall turn work deadline.
    TurnDuration,
    /// No model deadline. The independent idle timeout still applies.
    ModelTimeout,
    /// No pipeline deadline. Tool-specific deadlines still apply.
    ToolDuration,
    /// Consecutive errors warn without stopping.
    ConsecutiveErrors,
    /// Identical calls warn without stopping.
    Repeats,
    /// Repeated sequences warn without stopping.
    Cycles,
}

impl Limits {
    /// Clear a cap without changing sibling limits or warnings.
    pub fn automatic(&mut self, limit: AutoLimit) {
        match limit {
            AutoLimit::Steps => self.steps = None,
            AutoLimit::TotalTokens => self.total_tokens = None,
            AutoLimit::ToolCalls => self.tool_calls = None,
            AutoLimit::TurnDuration => self.turn_duration = None,
            AutoLimit::ModelTimeout => self.model_timeout = None,
            AutoLimit::ToolDuration => self.tool_duration = None,
            AutoLimit::ConsecutiveErrors => {
                if let Some(guard) = &mut self.guards {
                    guard.errors = None;
                }
            }
            AutoLimit::Repeats => {
                if let Some(guard) = &mut self.guards {
                    guard.repeats = None;
                }
            }
            AutoLimit::Cycles => {
                if let Some(guard) = &mut self.guards {
                    guard.cycles = None;
                }
            }
        }
    }
}

/// A completed or budget-forced answer eligible for confirmation.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FinalAnswer {
    /// The text that stands unless a replacement is confirmed.
    pub text: String,
    /// Why regular work ended.
    pub reason: EndReason,
    /// Early exhaustion trigger, if applicable.
    pub trigger: Option<BudgetTrigger>,
}

/// The optional message opening the review window. No prompt means the original draft stands.
pub enum FinalPrompt {
    /// A typed input. The host supplies a fresh message identifier.
    Input(UserMessage),
    /// The exact message supplied by the application.
    Message(Message),
}

impl From<UserMessage> for FinalPrompt {
    fn from(input: UserMessage) -> Self {
        Self::Input(input)
    }
}

impl From<Message> for FinalPrompt {
    fn from(message: Message) -> Self {
        Self::Message(message)
    }
}

type Prompt = Arc<dyn Fn(FinalAnswer) -> Result<Option<FinalPrompt>, Error> + Send + Sync>;

/// Synchronous direct-turn review callbacks. Disabled by default. Only listed tools
/// may run during the extra steps allowed by [Limits::finalize_steps].
#[derive(Clone)]
pub struct TurnFinalize {
    pub(super) tools: Vec<String>,
    prompt: Prompt,
    confirmed: Arc<dyn Fn() -> Result<bool, Error> + Send + Sync>,
}

impl std::fmt::Debug for TurnFinalize {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TurnFinalize")
            .field("tools", &self.tools)
            .finish_non_exhaustive()
    }
}

impl TurnFinalize {
    /// Open review with the returned prompt, or skip with None. The second callback
    /// must confirm a nonblank replacement before it can supersede the draft.
    pub fn new<P: Into<FinalPrompt>>(
        tools: impl IntoIterator<Item = impl Into<String>>,
        prompt: impl Fn(FinalAnswer) -> Result<Option<P>, Error> + Send + Sync + 'static,
        confirmed: impl Fn() -> Result<bool, Error> + Send + Sync + 'static,
    ) -> Self {
        Self {
            tools: tools.into_iter().map(Into::into).collect(),
            prompt: Arc::new(move |answer| prompt(answer).map(|input| input.map(Into::into))),
            confirmed: Arc::new(confirmed),
        }
    }
}

impl RequestTemplate {
    fn review(&self) -> Result<&TurnFinalize, Error> {
        self.definition
            .finalize
            .as_ref()
            .ok_or_else(|| Error::host("missing finalization callbacks"))
    }

    /// Perform one requested prompt callback. Allocate an id only for a fresh typed input.
    pub fn final_prompt(
        &self,
        id: EffectId,
        proposed: Proposed,
        identity: impl FnOnce() -> Result<String, Error>,
    ) -> Result<Completion, Error> {
        let reason = EndReason::from_engine(&proposed.reason, None)?;
        let trigger = match proposed.reason {
            Reason::BudgetExhausted { trigger, .. } => trigger,
            _ => None,
        };
        let prompt = (self.review()?.prompt)(FinalAnswer {
            text: proposed.text,
            reason,
            trigger,
        })?;
        let message = match prompt {
            Some(FinalPrompt::Input(input)) => Some(Arc::new(input.into_message(identity()?))),
            Some(FinalPrompt::Message(message)) => Some(Arc::new(message)),
            None => None,
        };
        Ok(Completion::FinalPrompted { id, message })
    }

    /// Run the requested confirmation. No callback runs if the engine rejected the revision.
    pub fn final_confirmed(&self, id: EffectId) -> Result<Completion, Error> {
        Ok(Completion::FinalConfirmed {
            id,
            confirmed: (self.review()?.confirmed)()?,
        })
    }
}

impl super::Definition {
    pub(super) fn configure_review(&self, config: &mut super::SessionConfig) -> Result<(), Error> {
        config.finalize_tools = self.finalize.as_ref().map(|review| review.tools.clone());
        config.tool_budget_remind_at = self
            .tool_budget_remind_at
            .as_ref()
            .map(|values| {
                let values: Vec<f64> = values.iter().copied().map(f64::from).collect();
                values
                    .try_into()
                    .map_err(|_| Error::config("tool reminders must be positive"))
            })
            .transpose()?;
        Ok(())
    }
}
