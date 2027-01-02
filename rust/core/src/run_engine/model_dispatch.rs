//! Dispatch and checkpoint phases for one model request.
use super::Messages;
use super::{AgentRun, Effect, EffectId, Event, Fault, ModelFailure, ModelStage, Phase, Round, Step, model_assembly};

use super::Pending;
use super::host_executor::{HostAction, HostOperation};
use super::protocol::publications::Oversized;

/// A checkpoint can reject an already oversized request. Keep the deferred
/// limit failure until the exact checkpoint ticket returns. The host holds
/// the request object, never the choice between these failures.
pub(super) enum Admission {
    New(Option<ModelFailure>),
    Waiting(EffectId, Option<ModelFailure>),
    Done,
}

pub(super) enum Receipt {
    Request {
        id: EffectId,
        messages: Messages,
        checkpoint: bool,
    },
    Checkpoint {
        request: EffectId,
        failure: Option<String>,
    },
}

pub(super) enum Dispatch {
    Direct(EffectId, Messages),
    Saved(EffectId),
    /// The request is too large. The host of a checkpoint already has its messages.
    Oversized(ModelFailure, Option<Messages>),
    Reject(ModelFailure),
}

impl HostOperation for Admission {
    type Effect = (EffectId, Messages);
    type Receipt = Receipt;
    type Output = Dispatch;
    type Error = Fault;

    fn resume(&mut self, receipt: Receipt) -> HostAction<Self::Effect, Dispatch, Fault> {
        use HostAction::{Effect, Finish, Throw};
        match (std::mem::replace(self, Self::Done), receipt) {
            (
                Self::New(limit),
                Receipt::Request {
                    id,
                    messages,
                    checkpoint,
                },
            ) => {
                if checkpoint {
                    *self = Self::Waiting(id, limit);
                    Effect((id, messages))
                } else {
                    Finish(match limit {
                        Some(failure) => Dispatch::Oversized(failure, Some(messages)),
                        None => Dispatch::Direct(id, messages),
                    })
                }
            }
            (Self::Waiting(ticket, limit), Receipt::Checkpoint { request, failure }) if ticket == request => {
                Finish(match (failure, limit) {
                    (Some(failure), _) => Dispatch::Reject(ModelFailure::checkpoint_failed(failure)),
                    (None, Some(failure)) => Dispatch::Oversized(failure, None),
                    (None, None) => Dispatch::Saved(request),
                })
            }
            _ => Throw(Fault::CompletionKind),
        }
    }
}

impl AgentRun {
    pub(super) fn model_pending(&self) -> bool {
        matches!(self.pending.as_slice(), [Pending::Model(_) | Pending::CloseModel(_)])
    }

    pub(super) fn issue_model(&mut self, step: &mut Step, messages: Messages) -> Result<(), Fault> {
        self.apply_deep_steering()?;
        self.pending_objective = false;
        if let Some(deep) = &mut self.deep {
            deep.start_model_text();
        }
        if self.refresh.request {
            let id = self.next_id()?;
            self.phase = Phase::CaptureCatalog(messages);
            step.effects.push(Effect::CaptureModelCatalog {
                id,
                context_only: false,
                pair_if_empty: false,
                disable_choice: self.model_stage.request_change(true).disable_tools,
                dispatch: None,
            });
            Ok(())
        } else {
            self.dispatch_captured_model(step, messages)
        }
    }

    /// A reply follows tool results only if no input of a person came between.
    pub(super) fn forget_answered_tools(&mut self) {
        let is_tool = |message: &crate::model::Message| {
            let source = message.extra.get("source").and_then(|source| source.get("kind"));
            source.is_some_and(|kind| kind == "tool")
        };
        let mut later = self.history.iter().rev().take_while(|message| !is_tool(message));
        if later.any(|message| super::history_log::human_input(message)) {
            self.recent_tool_results.clear();
        }
    }

    pub(super) fn dispatch_captured_model(&mut self, step: &mut Step, mut messages: Messages) -> Result<(), Fault> {
        if let Some(shared) = &self.team_memory
            && let Some(text) = shared.read().map_err(|_| Fault::InvalidMemory)?
        {
            use crate::model::{ContentBlock, ExtraFields, Message};
            use serde_json::json;
            messages.insert(
                0,
                std::sync::Arc::new(Message {
                    role: "user".into(),
                    content: vec![ContentBlock {
                        kind: "text".into(),
                        fields: ExtraFields::from_iter([("text".into(), json!(text))]),
                    }],
                    extra: ExtraFields::from_iter([
                        ("id".into(), json!(format!("team-memory:{}", self.steps))),
                        ("source".into(), json!({"kind":"app","producer":"team-memory"})),
                    ]),
                }),
            );
        }
        self.request_images.project(&mut messages)?;
        let failed = self
            .request_limit
            .as_ref()
            .map(|limit| limit.check(self.model_stage, &messages))
            .transpose()?
            .flatten();
        let id = self.next_id()?;
        let receipt = Receipt::Request {
            id,
            messages,
            checkpoint: self.config.hooks.checkpoints_model(),
        };
        self.admit_model(step, Admission::New(failed), receipt)
    }

    pub(super) fn resolve_model_checkpoint(
        &mut self,
        step: &mut Step,
        request: EffectId,
        failure: Option<String>,
    ) -> Result<(), Fault> {
        let Phase::ModelCheckpoint(admission) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        self.admit_model(step, admission, Receipt::Checkpoint { request, failure })
    }

    fn admit_model(&mut self, step: &mut Step, mut admission: Admission, receipt: Receipt) -> Result<(), Fault> {
        let stage = self.model_stage;
        let effect = match admission.resume(receipt) {
            HostAction::Effect((id, messages)) => {
                self.phase = Phase::ModelCheckpoint(admission);
                step.effects.push(Effect::CheckpointModel { id, messages, stage });
                return Ok(());
            }
            HostAction::Finish(Dispatch::Direct(id, messages)) => Effect::Model { id, messages, stage },
            HostAction::Finish(Dispatch::Saved(request)) => Effect::DispatchModel {
                id: self.next_id()?,
                request,
                stage,
            },
            HostAction::Finish(Dispatch::Oversized(failure, messages)) => {
                self.announce_step(step);
                self.emit_step_end(step);
                step.oversized = Some(Box::new(Oversized {
                    failure: failure.clone(),
                    stage,
                    messages,
                }));
                return self.reject_model_request(step, failure);
            }
            HostAction::Finish(Dispatch::Reject(error)) => {
                return self.reject_model_request(step, error);
            }
            HostAction::Throw(fault) => return Err(fault),
        };
        self.start_model(step, effect);
        Ok(())
    }

    pub(super) fn reject_model_request(&mut self, step: &mut Step, failure: ModelFailure) -> Result<(), Fault> {
        let draft = model_assembly::Assembly {
            blocks: vec![],
            indexes: vec![],
            replay: None,
            duplicate_ids: vec![],
        };
        self.injected.open = false;
        self.project_injected(step);
        let round = super::request_retry::RetryRound {
            failure,
            draft,
            usage: None,
        };
        self.review_failed_round(step, round)
    }

    fn start_model(&mut self, step: &mut Step, effect: Effect) {
        let round = Round::new(self.config.model_limits)
            .with_model_stage(self.model_stage)
            .literal(self.opened.surface.shows_literal_text());
        step.model_wait_ms = round.read_start_delay();
        self.injected.open = true;
        self.phase = Phase::Model(Box::new(round));
        self.announce_step(step);
        step.effects.push(effect);
    }

    pub(super) fn announce_step(&self, step: &mut Step) {
        if self.config.emit_events {
            step.events.push(Event::StepStart {
                turn: self.config.turn,
                step: self.steps,
                forced_final: (self.model_stage == ModelStage::ForcedFinal).then_some(true),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint(admission: &mut Admission) {
        let start = Receipt::Request {
            id: EffectId(2),
            messages: Messages::default(),
            checkpoint: true,
        };
        assert!(matches!(admission.resume(start), HostAction::Effect((EffectId(2), _))));
    }

    #[test]
    fn direct_route_resolves_without_a_checkpoint() {
        let request = || Receipt::Request {
            id: EffectId(3),
            messages: Messages::default(),
            checkpoint: false,
        };
        assert!(matches!(
            Admission::New(None).resume(request()),
            HostAction::Finish(Dispatch::Direct(EffectId(3), _))
        ));
        let failure = ModelFailure::response_limit("body".into());
        assert!(matches!(
            Admission::New(Some(failure)).resume(request()),
            HostAction::Finish(Dispatch::Oversized(_, Some(_)))
        ));
    }

    #[test]
    fn checkpoint_keeps_the_oversized_request_messages() {
        let mut admission = Admission::New(Some(ModelFailure::response_limit("body".into())));
        checkpoint(&mut admission);
        let receipt = Receipt::Checkpoint {
            request: EffectId(2),
            failure: None,
        };
        assert!(matches!(
            admission.resume(receipt),
            HostAction::Finish(Dispatch::Oversized(_, None))
        ));
    }

    #[test]
    fn checkpoint_failure_precedes_the_deferred_size_error() {
        let mut admission = Admission::New(Some(ModelFailure::response_limit("test".into())));
        checkpoint(&mut admission);
        let receipt = Receipt::Checkpoint {
            request: EffectId(2),
            failure: Some("write".into()),
        };
        assert!(
            matches!(admission.resume(receipt), HostAction::Finish(Dispatch::Reject(failure))
            if failure.code == "CHECKPOINT_FAILED" && failure.message == "history checkpoint failed: write")
        );
    }

    #[test]
    fn dispatch_accepts_only_the_issued_ticket_once() {
        for id in [1, 2] {
            let mut admission = Admission::New(None);
            checkpoint(&mut admission);
            let receipt = || Receipt::Checkpoint {
                request: EffectId(id),
                failure: None,
            };
            let result = admission.resume(receipt());
            if id == 2 {
                assert!(matches!(result, HostAction::Finish(Dispatch::Saved(EffectId(2)))));
            } else {
                assert!(matches!(result, HostAction::Throw(Fault::CompletionKind)));
            }
            assert!(matches!(
                admission.resume(receipt()),
                HostAction::Throw(Fault::CompletionKind)
            ));
        }
    }
}
