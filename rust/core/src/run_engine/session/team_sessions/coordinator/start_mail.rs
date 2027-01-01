//! Pass the messages that a worker needs for its run through the sender of the host.
use super::super::{
    JsonTeamSessions,
    mailbox::{Delivery, Input, Staged},
    worker_setup::continuations::Attempt,
};
use super::{
    Coordinator, Fault, ManagedFault, MemberId, Stamp, Status, TeamRun, WireFault, WorkerTerminal,
    caller_mail::{Reply, Send},
    decode, encode, worker_id,
};
use crate::run_engine::{ModelFailure, Reason};
use serde::Deserialize;

#[derive(Clone, Copy)]
pub(super) enum Step {
    Task,
    Dependency,
    Input,
}

pub(super) struct Start {
    step: Step,
    member: MemberId,
    pub(super) item: Staged,
    /// The limit of the host for a report that the worker needs before it starts.
    pub(super) timeout_ms: Option<u32>,
}

/// What the end of a delivery changes: the workers that can start now, and the one that cannot.
#[derive(Default)]
pub(super) struct Ended {
    pub(super) ready: Vec<MemberId>,
    pub(super) failed: Option<serde_json::Value>,
}

impl Coordinator {
    /// The host sends every message of the team from now on.
    pub(super) fn use_host_sender(&mut self) {
        self.caller_mail.get_or_insert_default().tools_only = false;
        self.prompt_setup = false;
    }

    /// Keep a message that the sender of the host still has to pass on.
    pub(super) fn hold_for_host(&mut self, member: MemberId, item: Staged) -> Option<Staged> {
        match &mut self.caller_mail {
            Some(mail) if item.held() => {
                mail.starts.insert(member, item);
                None
            }
            _ => Some(item),
        }
    }

    pub(super) fn expects_task(&self, member: MemberId) -> bool {
        self.caller_mail
            .as_ref()
            .is_some_and(|mail| mail.starts.contains_key(&member))
    }

    pub(super) fn forget_start(&mut self, member: MemberId) {
        if let Some(mail) = &mut self.caller_mail {
            mail.starts.remove(&member);
        }
    }

    pub(super) fn stage_held(&mut self, step: Step, member: MemberId) -> Result<Option<Send>, WireFault> {
        let Some(mail) = &mut self.caller_mail else {
            return Ok(None);
        };
        let Some(item) = mail.starts.remove(&member) else {
            return Ok(None);
        };
        mail.stage_start(Start {
            step,
            member,
            item,
            timeout_ms: None,
        })
        .map(Some)
    }

    fn stage_dependency(&mut self, member: MemberId, stamp: &Stamp) -> Result<Option<Send>, ManagedFault> {
        let id = worker_id(member)?;
        let Some(report) = self
            .members
            .dependency_context(id, self.limits.dependency_report_bytes)?
        else {
            return Ok(None);
        };
        let framed = self.frame_message(
            (MemberId::LEAD, member),
            (Input::Text(report), Delivery::Quiet),
            &stamp.at,
        )?;
        let mail = self.caller_mail.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        Ok(Some(mail.stage_start(Start {
            step: Step::Dependency,
            member,
            item: framed.hold(),
            timeout_ms: self.spawn_timeout_ms,
        })?))
    }
}

impl TeamRun {
    /// The messages of a worker that is about to run. There is no answer for one that must not run.
    fn stage_start(&mut self, member: MemberId, stamp: &Stamp) -> Result<Option<Vec<Send>>, ManagedFault> {
        let worker = worker_id(member)?;
        let Some(owner) = self.managed.as_mut().filter(|owner| !owner.closing) else {
            return Ok(None);
        };
        if owner.members.is_closing(worker) || owner.members.status(worker) != Some(Status::Running) {
            return Ok(None);
        }
        if !owner.sends_through_host() {
            return Ok(Some(Vec::new()));
        }
        // The start itself reports a dependency result that the team cannot send.
        let dependency = owner.stage_dependency(member, stamp).ok().flatten();
        let input = owner.stage_held(Step::Input, member)?;
        Ok(Some(dependency.into_iter().chain(input).collect()))
    }

    /// The sender of the host has passed the message on unchanged.
    fn accept_start(&mut self, member: MemberId, mut item: Staged) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let session = self
            .sessions
            .get_mut(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        owner.mailbox.check_admission([&item])?;
        if let Some(message) = item.take_message() {
            session.inject_message(message)?;
        }
        owner.publish_task(member, item)
    }
}

impl JsonTeamSessions {
    pub fn stage_start(&mut self, packet: &str) -> Result<String, ManagedFault> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Launch {
            member: MemberId,
            stamp: Stamp,
        }
        let Launch { member, stamp } = decode(packet)?;
        Ok(encode(&self.0.stage_start(member, &stamp)?)?)
    }

    pub(super) fn finish_start(&mut self, start: Start, reply: Reply, stamp: &Stamp) -> Result<Ended, ManagedFault> {
        let Start { step, member, item, .. } = start;
        let worker = worker_id(member)?;
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let waits = matches!(owner.members.status(worker), Some(Status::Pending | Status::Running));
        if owner.closing || owner.members.is_closing(worker) || !waits {
            return Ok(Ended::default());
        }
        let error = match reply.error {
            None if reply.used => self.0.accept_start(member, item).err().map(|error| error.to_string()),
            error => error,
        };
        let Some(error) = error else {
            self.started(step, member, stamp)?;
            return Ok(Ended::default());
        };
        let ready = match step {
            Step::Task => return self.reject_task(member, error, stamp),
            Step::Dependency => self.0.settle(member, handoff_error(&error), Some(stamp))?,
            Step::Input => self.0.reject_input(member, error, stamp)?,
        };
        Ok(Ended {
            ready,
            failed: Some(self.0.setup_worker_view(member)?),
        })
    }

    fn started(&mut self, step: Step, member: MemberId, stamp: &Stamp) -> Result<(), ManagedFault> {
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        match step {
            Step::Input => Ok(()),
            Step::Dependency => Ok(owner.members.delivered_dependencies(worker)?),
            Step::Task => {
                owner.accept_spawn((member, worker), Some(stamp))?;
                self.0.setup_finished(member, Attempt::Admitted, stamp)
            }
        }
    }

    /// A worker without its task leaves the team, and its name is free again.
    fn reject_task(&mut self, member: MemberId, error: String, stamp: &Stamp) -> Result<Ended, ManagedFault> {
        let ready = self.refuse_worker(member, error.clone(), stamp)?;
        self.0.setup_finished(
            member,
            Attempt::Failed {
                message: error.clone(),
                deadline: None,
            },
            stamp,
        )?;
        self.0.discard_failed_setup(member, stamp)?;
        Ok(Ended {
            ready,
            failed: Some(serde_json::json!({ "fault": error })),
        })
    }
}

/// The worker never starts, because it would not know what its dependencies have found.
pub(in crate::run_engine::session::team_sessions) fn handoff_error(error: &str) -> WorkerTerminal {
    WorkerTerminal {
        reason: Reason::Error {
            failure: ModelFailure::local(ModelFailure::HANDOFF, format!("dependency handoff failed: {error}")),
        },
        error: None,
        text: String::new(),
        completed: false,
        yielded: false,
        timeout_ms: None,
        structured: None,
    }
}
