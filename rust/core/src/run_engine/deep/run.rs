//! Keep run-local completion control and its tool-batch eligibility in Rust.
use super::{Call, Deep, Generation, Mode, Submission};
use crate::run_engine::{AgentRun, Fault, Phase, ToolCall, ToolOutcome, ToolResult, protocol::ToolFailure};
use serde_json::Value;

enum LeadState {
    Ready,
    WaitingForWorkers,
}

pub(in crate::run_engine) struct Run {
    pub(super) gate: Deep,
    pub(super) generation: Generation,
    pub(super) request_generation: Generation,
    /// The last answer that the reader has seen.
    pub(super) shown: Option<String>,
    pub(super) marker_reply: bool,
    /// The person left a question. The run then ends with the answer that it has.
    pub(in crate::run_engine) left: bool,
    lead: LeadState,
    can_submit: bool,
    queued_steering: bool,
    pub(in crate::run_engine) clarification: Option<super::clarification::Request>,
}

impl Run {
    pub(in crate::run_engine) fn set_waiting_for_workers(&mut self, waiting: bool) {
        self.lead = if waiting {
            LeadState::WaitingForWorkers
        } else {
            LeadState::Ready
        };
    }

    pub(super) fn waiting_for_workers(&self) -> bool {
        matches!(self.lead, LeadState::WaitingForWorkers)
    }

    pub(in crate::run_engine) fn for_mode(mode: Mode) -> Option<Box<Self>> {
        (mode != Mode::Basic).then(|| {
            Box::new(Self {
                gate: Deep::default(),
                generation: Generation(0),
                request_generation: Generation(0),
                lead: LeadState::Ready,
                can_submit: false,
                queued_steering: false,
                clarification: None,
                shown: None,
                marker_reply: false,
                left: false,
            })
        })
    }

    pub(in crate::run_engine) fn answered_clarification(&mut self) {
        self.gate.answered_clarification();
    }

    pub(in crate::run_engine) fn completion(&self) -> Option<&Submission> {
        self.gate.completion()
    }

    /// Whether the answer of the run passed its self-check.
    pub(in crate::run_engine) fn confirmed(&self) -> bool {
        self.completion().is_some() && !self.left
    }

    pub(in crate::run_engine) fn steer(&mut self) -> Result<(), Fault> {
        self.generation.0 = self.generation.0.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.gate.steering(self.generation);
        Ok(())
    }
}

fn accepts(result: &ToolResult) -> bool {
    let accepted = result.value.as_ref().and_then(|value| value.get("accepted"));
    !result.is_error && accepted.and_then(Value::as_bool) == Some(true)
}

pub(in crate::run_engine) fn changes_objective(message: &crate::model::Message) -> bool {
    let Ok(answer) = crate::agent_mode::answer::marker::objective(message.role == "user", |sources| {
        let source = message
            .extra
            .get("source")
            .and_then(|source| source.get("kind"))
            .and_then(Value::as_str);
        Ok::<_, std::convert::Infallible>(source.is_some_and(|kind| sources.contains(&kind)))
    });
    answer.unwrap_or(false)
}

impl AgentRun {
    pub(in crate::run_engine) fn reconcile_objective<'a>(
        &mut self,
        messages: impl IntoIterator<Item = &'a std::sync::Arc<crate::model::Message>>,
    ) -> Result<(), Fault> {
        if messages.into_iter().any(|message| changes_objective(message)) {
            self.note_pending_objective()?;
        }
        Ok(())
    }

    pub(in crate::run_engine) fn note_pending_objective(&mut self) -> Result<(), Fault> {
        self.pending_objective = true;
        if let Some(deep) = &mut self.deep {
            if matches!(
                self.phase,
                Phase::Model(_) | Phase::ModelCheckpoint(_) | Phase::CaptureCatalog(_)
            ) {
                // The in-flight confirmation cannot see the queued objective.
                // Keep its accepted draft until that reply has been published.
                deep.queued_steering = true;
            } else {
                deep.steer()?;
            }
        }
        Ok(())
    }

    pub(in crate::run_engine) fn apply_deep_steering(&mut self) -> Result<(), Fault> {
        if let Some(deep) = &mut self.deep
            && std::mem::take(&mut deep.queued_steering)
        {
            deep.steer()?;
        }
        Ok(())
    }

    pub(in crate::run_engine) fn begin_deep_batch(&mut self, calls: &[ToolCall]) {
        let Some(run) = &mut self.deep else {
            return;
        };
        let catalog = &self.tool_catalog;
        let positions = calls.iter().map(|call| {
            let name = call.tool_name.as_str();
            Call {
                name,
                completion_exempt: catalog.get(name).is_some_and(|tool| tool.completion_exempt),
            }
        });
        run.gate.begin_step();
        run.can_submit = super::isolated_submission(positions);
    }

    pub(in crate::run_engine) fn finish_deep_batch(&mut self) {
        if let Some(run) = &mut self.deep {
            run.gate.finish_step(run.can_submit, run.generation);
        }
    }

    pub(in crate::run_engine) fn complete_deep_tool(
        &mut self,
        (call, admitted): (&ToolCall, bool),
        result: &ToolResult,
    ) {
        if let Some(run) = &mut self.deep {
            let name = call.tool_name.as_str();
            // A hook behind the submission can still refuse it.
            if name == super::SUBMIT && !accepts(result) {
                run.gate.refuse_submission();
            }
            run.gate.tool_completed(
                Call {
                    name,
                    completion_exempt: self.tool_catalog.get(name).is_some_and(|tool| tool.completion_exempt),
                },
                admitted,
            );
        }
    }

    pub(in crate::run_engine) fn execute_self_check(&mut self, input: Value) -> Result<ToolOutcome, Fault> {
        let run = self.deep.as_mut().ok_or(Fault::InvalidConfig)?;
        let output = run
            .gate
            .admitted_submission(input, run.can_submit, run.request_generation);
        let result = match output {
            Ok(value) => ToolOutcome {
                admitted: true,
                value: Some(value),
                ..ToolOutcome::default()
            },
            Err(message) => ToolOutcome {
                error: Some(ToolFailure {
                    extra: Default::default(),
                    code: "INVALID_ARGUMENTS".into(),
                    message: format!("invalid arguments: {message}"),
                }),
                ..ToolOutcome::default()
            },
        };
        Ok(result)
    }
}
