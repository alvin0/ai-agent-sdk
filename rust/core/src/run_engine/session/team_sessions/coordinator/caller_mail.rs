//! Hold user-overridden delivery effects outside the mailbox until their receipts arrive.
use super::super::{
    JsonTeamSessions,
    mailbox::{Delivery, Input, OwnedReceipt, Prepared},
};
use super::{Coordinator, Fault, ManagedFault, MemberId, Stamp, Status, WireFault, WorkerTerminal, decode, worker_id};
use crate::{
    run_engine::{ModelFailure, Reason},
    team::settlement_queue::Notice,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
struct Ticket(u32);

#[derive(Serialize)]
pub(super) struct Send {
    ticket: Ticket,
    from: String,
    target: String,
    message: String,
    receipt: OwnedReceipt,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    ticket: Ticket,
    error: Option<String>,
}

enum Pending {
    Report(Notice, Prepared),
    Dependency(MemberId, Prepared),
}

#[derive(Default)]
pub(super) struct Mail {
    next: u32,
    pending: BTreeMap<Ticket, Pending>,
    outgoing: Vec<Send>,
}

fn invalid() -> WireFault {
    WireFault::Run(Fault::CompletionOrder)
}

impl Mail {
    fn reserve(&mut self, pending: Pending) -> Result<Ticket, WireFault> {
        self.next = self.next.checked_add(1).ok_or(WireFault::Run(Fault::IdExhausted))?;
        let ticket = Ticket(self.next);
        self.pending.insert(ticket, pending);
        Ok(ticket)
    }
}

impl Coordinator {
    pub(super) fn stage_report(&mut self, notice: Notice, stamp: &Stamp) -> Result<(), ManagedFault> {
        let sender = self.address(&notice.sender).ok_or_else(invalid)?;
        let framed = self.frame_message(
            (sender, MemberId::LEAD),
            (Input::Text(notice.text.clone()), Delivery::Quiet),
            &stamp.at,
        )?;
        let mail = self.caller_mail.as_mut().ok_or_else(invalid)?;
        let message = notice.text.clone();
        let from = notice.sender.clone();
        let receipt = framed.receipt();
        let ticket = mail.reserve(Pending::Report(notice, framed))?;
        mail.outgoing.push(Send {
            ticket,
            from,
            target: self.lead_name.clone(),
            message,
            receipt,
        });
        Ok(())
    }

    pub(super) fn stage_dependency(&mut self, member: MemberId, stamp: &Stamp) -> Result<Option<Send>, ManagedFault> {
        let id = worker_id(member)?;
        if self.caller_mail.is_none() || self.members.status(id) != Some(Status::Running) {
            return Ok(None);
        }
        let Some(message) = self.members.dependency_context(id, self.dependency_report_bytes)? else {
            return Ok(None);
        };
        let framed = self.frame_message(
            (MemberId::LEAD, member),
            (Input::Text(message.clone()), Delivery::Quiet),
            &stamp.at,
        )?;
        let receipt = framed.receipt();
        let target = self.member_name(member)?.to_owned();
        let ticket = self
            .caller_mail
            .as_mut()
            .ok_or_else(invalid)?
            .reserve(Pending::Dependency(member, framed))?;
        Ok(Some(Send {
            ticket,
            from: self.lead_name.clone(),
            target,
            message,
            receipt,
        }))
    }

    pub(in crate::run_engine::session::team_sessions) fn publish_mail(
        &mut self,
        output: &mut String,
    ) -> Result<bool, WireFault> {
        if let Some(mail) = &mut self.caller_mail
            && !mail.outgoing.is_empty()
        {
            output.push_str(r#","mail":"#);
            output.push_str(&serde_json::to_string(&mail.outgoing).map_err(WireFault::Output)?);
            mail.outgoing.clear();
            return Ok(true);
        }
        Ok(false)
    }
}

impl JsonTeamSessions {
    pub fn cancel_member(&mut self, member: f64, input: &str) -> Result<String, ManagedFault> {
        let close = self.0.close_worker(MemberId::from_js(member)?, &decode(input)?, true)?;
        self.publish_wait_boundary(&close.previous, close.ready)
    }

    pub fn finish_mail(&mut self, input: &str) -> Result<String, ManagedFault> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Batch {
            stamp: Stamp,
            replies: Vec<Reply>,
        }
        let Batch { stamp, replies } = decode(input)?;
        let mut seen = BTreeSet::new();
        let mail = self
            .0
            .managed
            .as_ref()
            .and_then(|owner| owner.caller_mail.as_ref())
            .ok_or_else(invalid)?;
        if replies
            .iter()
            .any(|reply| !seen.insert(reply.ticket) || !mail.pending.contains_key(&reply.ticket))
        {
            return Err(invalid().into());
        }
        let mut ready = Vec::new();
        let mut failed = Vec::new();
        for reply in replies {
            let owner = self.0.managed.as_mut().ok_or_else(invalid)?;
            let mail = owner.caller_mail.as_mut().ok_or_else(invalid)?;
            match (mail.pending.remove(&reply.ticket).ok_or_else(invalid)?, reply.error) {
                (Pending::Report(notice, frame), error) => {
                    let lead = self.0.sessions.get_mut(&MemberId::LEAD).ok_or_else(invalid)?;
                    let route = owner.dispatch_report(lead, &notice, error.is_none().then_some(frame))?;
                    owner.lead_received.extend(notice.settlements).map_err(WireFault::Run)?;
                    owner.timeline.notice((notice.workers, route), Some(&stamp));
                }
                (Pending::Dependency(member, _), Some(error)) => {
                    ready.extend(self.0.settle_failed_setup(member, handoff_error(error), &stamp)?);
                    failed.push(self.0.setup_worker_view(member)?);
                }
                (Pending::Dependency(member, frame), None) => {
                    let session = self.0.sessions.get_mut(&member).ok_or_else(invalid)?;
                    let record = owner
                        .deliver_message(frame, |message| session.inject_message(message))?
                        .clone();
                    owner.timeline.message_accepted(record);
                    owner.members.delivered_dependencies(worker_id(member)?)?;
                }
            }
        }
        self.publish_wait_boundary(&failed, ready)
    }
}

fn handoff_error(error: String) -> WorkerTerminal {
    WorkerTerminal {
        reason: Reason::Error {
            failure: ModelFailure::local(
                "TEAM_DEPENDENCY_HANDOFF_FAILED",
                format!("Dependency handoff failed: {error}"),
            ),
        },
        error: None,
        text: String::new(),
        completed: false,
        yielded: false,
        timeout_ms: None,
        structured: None,
    }
}
