//! Hold user-overridden delivery effects outside the mailbox until their receipts arrive.
use super::super::{
    JsonTeamSessions,
    controls::{self, LocalResult},
    mailbox::{Delivery, OwnedReceipt, Prepared, Staged},
    worker_setup::{barriers::Caller, continuations::Released},
};
use super::{Coordinator, Fault, ManagedFault, MemberId, Stamp, WireFault, decode, report_delivery::Text, start_mail};
use crate::{run_engine::ToolOutcome, team::settlement_queue::Notice};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub(super) struct Ticket(u32);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Send {
    ticket: Ticket,
    from: String,
    target: String,
    message: String,
    /// The answer of the team, when the sender is still in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt: Option<OwnedReceipt>,
    /// How a message of a tool travels. The host sends it as its own message.
    #[serde(skip_serializing_if = "Option::is_none")]
    delivery: Option<Delivery>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    ticket: Ticket,
    pub(super) error: Option<String>,
    /// The sender of the host has passed the prepared message on. One that sends
    /// a changed message has delivered it by itself, and a silent one delivers nothing.
    pub(super) used: bool,
    /// What the sender of the host returned for a message of a tool.
    value: Option<Value>,
}

enum Pending {
    Report(Notice, Option<Prepared>),
    Start(start_mail::Start),
    Tool(Caller, Answer),
}

/// What a tool that sends a message returns.
pub(in crate::run_engine::session::team_sessions) enum Answer {
    Accepted(String),
    Receipt,
}

#[derive(Default)]
pub(super) struct Mail {
    pub(super) tools_only: bool,
    next: u32,
    pending: BTreeMap<Ticket, Pending>,
    outgoing: Vec<Send>,
    /// The task or the input of a worker that has not started yet.
    pub(super) starts: BTreeMap<MemberId, Staged>,
    pub(super) door: Option<super::report_door::Door>,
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

    pub(super) fn stage_start(&mut self, start: start_mail::Start) -> Result<Send, WireFault> {
        let [from, target, message] = start.item.record().envelope();
        let receipt = Some(start.item.record().owned_receipt());
        let timeout_ms = start.timeout_ms;
        Ok(Send {
            ticket: self.reserve(Pending::Start(start))?,
            from,
            target,
            message,
            receipt,
            delivery: None,
            timeout_ms,
        })
    }
}

impl Coordinator {
    pub(super) fn stage_report(&mut self, notice: Notice, (stamp, runs): (&Stamp, bool)) -> Result<(), ManagedFault> {
        let framed = self.frame_report(&notice, &stamp.at);
        let mail = self.caller_mail.as_mut().ok_or_else(invalid)?;
        let message = notice.text.clone();
        let from = notice.sender.clone();
        let receipt = framed.as_ref().map(Prepared::receipt);
        let ticket = mail.reserve(Pending::Report(notice, framed))?;
        if runs {
            mail.door = Some(super::report_door::Door::new(ticket));
        }
        mail.outgoing.push(Send {
            ticket,
            from,
            target: self.lead_name.clone(),
            message,
            receipt,
            delivery: None,
            timeout_ms: None,
        });
        Ok(())
    }

    /// Whether the host has its own sender for the messages of the team.
    pub(in crate::run_engine::session::team_sessions) fn sends_through_host(&self) -> bool {
        self.caller_mail.as_ref().is_some_and(|mail| !mail.tools_only)
    }

    /// Whether a report for the lead is still on its way.
    pub(super) fn sends_report(&self) -> bool {
        self.caller_mail
            .as_ref()
            .is_some_and(|mail| mail.pending.values().any(|item| matches!(item, Pending::Report(..))))
    }

    /// Whether the message of this call is still on its way.
    pub(super) fn sends_for(&self, caller: Caller) -> bool {
        self.caller_mail.as_ref().is_some_and(|mail| {
            mail.pending
                .values()
                .any(|item| matches!(item, Pending::Tool(call, _) if *call == caller))
        })
    }

    /// Let the host send the message of a tool.
    pub(in crate::run_engine::session::team_sessions) fn stage_tool_message(
        &mut self,
        (member, call): (MemberId, Caller),
        (target, message, delivery): (&str, &str, Delivery),
        answer: Answer,
    ) -> Result<LocalResult, ManagedFault> {
        let from = self.member_name(member)?.to_owned();
        let mail = self.caller_mail.get_or_insert_with(|| Mail {
            tools_only: true,
            ..Mail::default()
        });
        let ticket = mail.reserve(Pending::Tool(call, answer))?;
        mail.outgoing.push(Send {
            ticket,
            from,
            target: target.into(),
            message: message.into(),
            receipt: None,
            delivery: Some(delivery),
            timeout_ms: None,
        });
        Ok(LocalResult::Sending)
    }

    pub(in crate::run_engine::session::team_sessions) fn publish_mail(
        &mut self,
        output: &mut String,
    ) -> Result<bool, WireFault> {
        let mail = self.take_mail();
        if !mail.is_empty() {
            output.push_str(r#","mail":"#);
            output.push_str(&serde_json::to_string(&mail).map_err(WireFault::Output)?);
        }
        Ok(!mail.is_empty())
    }

    /// The messages that the host has to send now.
    pub(super) fn take_mail(&mut self) -> Vec<Send> {
        self.caller_mail
            .as_mut()
            .map_or_else(Vec::new, |mail| std::mem::take(&mut mail.outgoing))
    }
}

impl Answer {
    /// The result of the tool, or the reason why there was no delivery.
    pub(in crate::run_engine::session::team_sessions) fn outcome(
        self,
        sent: Result<Value, String>,
    ) -> Result<ToolOutcome, ManagedFault> {
        match (self, sent) {
            (_, Err(error)) => Ok(controls::failure("TOOL_FAILED", error)),
            (Self::Accepted(target), _) => controls::rendered(json!({"target":target,"accepted":true})),
            (Self::Receipt, Ok(receipt)) => controls::indented(receipt),
        }
    }
}

impl JsonTeamSessions {
    pub fn cancel_member(&mut self, member: f64, input: &str) -> Result<String, ManagedFault> {
        let close = self.0.close_worker(MemberId::from_js(member)?, &decode(input)?, true)?;
        self.publish_wait_boundary(&close.previous, close.ready)
    }

    fn finish_idle_mail(&mut self, stamp: Stamp) -> Result<String, ManagedFault> {
        self.0
            .managed
            .as_mut()
            .ok_or_else(invalid)?
            .timeline
            .release_after_idle(&stamp);
        self.0.flush_lead_notices(Some(&stamp))?;
        self.publish_wait_boundary(&Vec::<Value>::new(), Vec::new())
    }

    /// Finish the deliveries that the sender of the host has answered. The result has
    /// the workers that did not start because of a failed delivery.
    pub fn finish_mail(&mut self, input: &str) -> Result<String, ManagedFault> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Batch {
            stamp: Stamp,
            replies: Vec<Reply>,
        }
        let Batch { stamp, replies } = decode(input)?;
        if replies.is_empty() {
            return self.finish_idle_mail(stamp);
        }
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
            match mail.pending.remove(&reply.ticket).ok_or_else(invalid)? {
                Pending::Report(notice, frame) => {
                    let text = match (reply.error, reply.used) {
                        (Some(_), _) => Text::Plain,
                        (None, true) => frame.map_or(Text::Plain, |frame| Text::Framed(Box::new(frame))),
                        (None, false) => Text::Sent,
                    };
                    let lead = self.0.sessions.get_mut(&MemberId::LEAD).ok_or_else(invalid)?;
                    let route = owner.dispatch_report(lead, &notice, text)?;
                    owner.lead_received.extend(notice.settlements).map_err(WireFault::Run)?;
                    owner.timeline.notice((notice.workers, route), Some(&stamp));
                    owner.announce_report_wake(Some(&stamp));
                    owner.answer_door(reply.ticket, &stamp);
                }
                Pending::Tool(call, answer) => {
                    let sent = reply.error.map_or_else(|| Ok(reply.value.unwrap_or_default()), Err);
                    let released = Released::Complete(Box::new(answer.outcome(sent)?));
                    self.0.release_call(call, released, &stamp);
                }
                Pending::Start(start) => {
                    let ended = self.finish_start(start, reply, &stamp)?;
                    ready.extend(ended.ready);
                    failed.extend(ended.failed);
                }
            }
        }
        self.publish_wait_boundary(&failed, ready)
    }
}
