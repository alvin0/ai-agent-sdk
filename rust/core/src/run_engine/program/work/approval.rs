//! The wait of a child for a person. The run shows it as public events and
//! counts it as one of its operations.
use super::{Completion, Effect};
use crate::run_engine::{
    Event,
    deep::clarification::{Abort, PublicResponse, Request},
    observation::record::Ended,
    report::Status,
    tool_policy_driver::broker_end,
};
use serde_json::json;

/// The end of a wait, and what the consumers of the events hear of it.
pub(in crate::run_engine) struct Answered {
    pub(in crate::run_engine) ended: Ended,
    pub(in crate::run_engine) event: Option<Event>,
    /// The person left the question, so nobody challenges the answer of the run any more.
    pub(in crate::run_engine) left: bool,
}

impl Answered {
    /// A hook ended the run before anybody could answer.
    pub(in crate::run_engine::program) fn stopped(code: &str, message: &str) -> Self {
        Self {
            ended: Ended {
                status: Status::Error,
                error: Some(json!({ "code": code, "message": message })),
            },
            event: None,
            left: false,
        }
    }

    /// Did a person answer a question?
    pub(in crate::run_engine) const fn heard(&self) -> bool {
        matches!(
            self.event,
            Some(Event::UserInputResponse {
                response: PublicResponse::Answered(_),
                ..
            })
        )
    }
}

impl From<Ended> for Answered {
    fn from(ended: Ended) -> Self {
        Self {
            ended,
            event: None,
            left: false,
        }
    }
}

/// What changed since the last packet of the child.
#[derive(Default)]
pub(in crate::run_engine) struct Approval {
    pub(in crate::run_engine) asked: Option<Event>,
    pub(in crate::run_engine) answered: Option<Answered>,
}

enum Open {
    Approval,
    /// The broker has the question, but its event comes behind the hooks.
    Asked,
    Question(Box<Request>),
}

#[derive(Default)]
pub(in crate::run_engine::program) struct Wait {
    open: Option<Open>,
    change: Approval,
}

impl Wait {
    /// An answer counts as aborted if its program had `closed`.
    pub(super) fn receive(&mut self, reply: &Completion, closed: bool) {
        if matches!(self.open, Some(Open::Approval))
            && let Completion::Authorized { replies } = reply
            && let Some(mut ended) = broker_end(replies)
        {
            if closed {
                ended.status = Status::Aborted;
            }
            self.finish(Some(ended.into()));
        }
    }

    pub(super) fn finish(&mut self, answered: Option<Answered>) {
        if answered.is_some() {
            self.open = None;
            self.change.answered = answered;
        }
    }

    /// Nobody needs the answer after the program ended. Nothing says how the wait for a `deaf`
    /// broker ends.
    pub(super) fn cut(&mut self, deaf: bool) {
        let Some(open) = self.open.take() else { return };
        let status = if deaf { Status::Unknown } else { Status::Aborted };
        let left = !matches!(open, Open::Approval);
        let event = match open {
            Open::Question(request) => Some(Event::UserInputResponse {
                request,
                response: PublicResponse::Abort(Abort::Abort),
            }),
            Open::Approval | Open::Asked => None,
        };
        self.change.answered = Some(Answered {
            ended: status.into(),
            event,
            left,
        });
    }

    pub(super) fn issue(&mut self, effect: Option<&mut Effect<'_>>) {
        match effect {
            Some(Effect::Authorize { approval, .. }) => {
                if let Some(request) = approval.take() {
                    self.open = Some(Open::Approval);
                    self.change.asked = Some(Event::ApprovalRequest { request });
                }
            }
            Some(Effect::Ask { .. }) => self.open = Some(Open::Asked),
            Some(Effect::Answer { request, .. }) => {
                let request = Box::new((*request).clone());
                self.open = Some(Open::Question(request.clone()));
                self.change.asked = Some(Event::UserInputRequest { request });
            }
            _ => (),
        }
    }

    pub(in crate::run_engine::program) fn take(&mut self) -> Approval {
        std::mem::take(&mut self.change)
    }
}
