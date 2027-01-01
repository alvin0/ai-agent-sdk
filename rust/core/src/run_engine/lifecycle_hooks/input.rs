//! Map typed engine requests to the public callback input, retaining worker identity.
use super::{
    admission::Payload,
    data::{HookData, HookEnd, HookErrorInfo, HookNotification, HookReason, HookSwitch},
    session::{End, Intent, Route, Source, Worker},
    typed::HookInput,
};
use crate::run_engine::{
    Reason,
    agent::{Cancel, Error},
};
use std::sync::Arc;

impl HookInput {
    /// Report a catalog activation. The skill id is independent of its source.
    /// As for new, the caller may supply session and turn identity before dispatch.
    pub fn activated_skill(skill: &crate::skill::sdk::SkillSummary) -> Self {
        Self::from_activation(skill.source.clone(), skill.id.clone())
    }

    pub(super) fn from_activation(source: String, id: String) -> Self {
        let event = crate::agent_definition::activation(source, id);
        Self::new(HookData::InstructionsLoaded {
            source: event.source,
            id: Some(event.id),
            load_reason: event.load_reason,
        })
    }

    /// Build input for a standalone handler. Session identifiers, turn and step are absent by default.
    pub fn new(data: HookData) -> Self {
        let mut input = Self {
            event: data.event(),
            prompt: None,
            last_assistant_message: None,
            subject: None,
            conversation_id: None,
            run_id: None,
            agent_id: None,
            agent_type: None,
            turn: None,
            step: None,
            cancel: Cancel::new(),
            data: Arc::new(data),
        };
        match input.data.as_ref() {
            HookData::SessionStart { source } => input.subject = Some(source.clone()),
            HookData::InstructionsLoaded { load_reason, .. } => input.subject = Some(load_reason.name().into()),
            HookData::UserPromptSubmit { prompt, .. } => input.prompt = Some(prompt.clone()),
            HookData::Stop {
                last_assistant_message, ..
            }
            | HookData::SubagentStop {
                last_assistant_message, ..
            } => {
                input.last_assistant_message = Some(last_assistant_message.clone());
            }
            _ => {}
        }
        input
    }

    /// Complete input for this lifecycle point, including tool arguments or terminal details.
    pub fn data(&self) -> &HookData {
        &self.data
    }

    pub(super) fn from_request(payload: Payload) -> Result<Self, Error> {
        let data = match payload {
            Payload::UserPromptSubmit { prompt, message } => HookData::UserPromptSubmit { prompt, message },
            Payload::Stop {
                reason,
                last_assistant_message,
                stop_hook_active,
            } => HookData::Stop {
                reason: HookReason(Box::new(reason)),
                last_assistant_message,
                stop_hook_active,
            },
            Payload::StopFailure { reason, uncoded } => {
                let Reason::Error { failure } = &reason else {
                    return Err(Error::host("missing stop failure"));
                };
                let error = HookErrorInfo {
                    code: (!uncoded).then(|| failure.code.clone()),
                    message: failure.message.clone(),
                };
                HookData::StopFailure {
                    reason: HookReason(Box::new(reason)),
                    error,
                }
            }
            Payload::Lifecycle { intent } => return Ok(Self::intent(intent)),
            Payload::Notification {
                notification_type,
                message,
            } => HookData::Notification {
                notification_type: match notification_type {
                    "approval-pending" => HookNotification::ApprovalPending,
                    "user-input-requested" => HookNotification::UserInputRequested,
                    "budget-warning" => HookNotification::BudgetWarning,
                    _ => HookNotification::Other,
                },
                message,
            },
        };
        Ok(Self::new(data))
    }

    fn intent(intent: Intent) -> Self {
        let data = match intent {
            Intent::Start { source } => HookData::SessionStart {
                source: match source {
                    Source::Startup => "startup",
                    Source::Resume => "resume",
                }
                .into(),
            },
            Intent::End { reason } => HookData::SessionEnd {
                reason: match reason {
                    End::Close => HookEnd::Close,
                    End::Reset => HookEnd::Reset,
                    End::Error => HookEnd::Error,
                },
            },
            Intent::InstructionsLoaded { source, load_reason } => HookData::InstructionsLoaded {
                source,
                id: None,
                load_reason,
            },
            Intent::PreModelSwitch { from, to } => HookData::PreModelSwitch(switch(from, to)),
            Intent::PostModelSwitch { from, to } => HookData::PostModelSwitch(switch(from, to)),
            Intent::SubagentStart { mut worker } => {
                let task = worker.task.take();
                return Self::worker(HookData::SubagentStart { task }, worker);
            }
            Intent::SubagentStop {
                worker,
                last_assistant_message,
                stop_hook_active,
            } => {
                return Self::worker(
                    HookData::SubagentStop {
                        last_assistant_message,
                        stop_hook_active,
                    },
                    worker,
                );
            }
        };
        Self::new(data)
    }

    fn worker(data: HookData, worker: Worker) -> Self {
        let mut input = Self::new(data);
        input.agent_id = Some(worker.agent_id);
        input.agent_type = Some(worker.agent_type);
        input
    }
}

fn switch(from: Route, to: Route) -> HookSwitch {
    HookSwitch {
        from_provider: Some(from.provider),
        from_model: Some(from.model),
        to_provider: Some(to.provider),
        to_model: to.model,
    }
}
