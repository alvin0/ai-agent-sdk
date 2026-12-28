//! Admit report notices to the audit mailbox without changing their model source.
use super::{Coordinator, JsonSession, ManagedFault, Stamp, WireFault, member_id};
use crate::{
    run_engine::session::team_sessions::{
        mailbox::Prepared,
        timeline::{NoticeRoute, WakeReason},
    },
    team::settlement_queue::Notice,
};
use serde_json::json;

/// How the text of a report reaches the lead.
pub(super) enum Text {
    /// As a message of its worker.
    Framed(Box<Prepared>),
    /// As a notice of the team.
    Plain,
    /// The sender of the host has kept it or has sent its own message.
    Sent,
}

impl Coordinator {
    pub(super) fn deliver_report(
        &mut self,
        lead: &mut JsonSession,
        notice: &Notice,
        stamp: Option<&Stamp>,
    ) -> Result<NoticeRoute, ManagedFault> {
        let framed = stamp.and_then(|stamp| self.frame_report(notice, &stamp.at));
        self.dispatch_report(
            lead,
            notice,
            framed.map_or(Text::Plain, |framed| Text::Framed(Box::new(framed))),
        )
    }

    /// A report comes from its worker while the team knows the worker.
    pub(super) fn frame_report(&mut self, notice: &Notice, at: &str) -> Option<Prepared> {
        let left = self.leaving.remove(&notice.sender);
        let agent = match self.address(&notice.sender) {
            Some(sender) => self.sender_address(sender.into()).ok()?.agent.to_owned(),
            None => left?,
        };
        let sender = (notice.sender.as_str(), agent.as_str());
        self.frame_for_lead(sender, notice.text.clone(), at).ok()
    }

    pub(super) fn dispatch_report(
        &mut self,
        lead: &mut JsonSession,
        notice: &Notice,
        text: Text,
    ) -> Result<NoticeRoute, ManagedFault> {
        let route = self.inject_report(lead, notice, text)?;
        let rouses = |name: &String| self.address(name).is_some_and(|sender| self.rouses(sender));
        let asks = lead.active.is_none() && (self.lead_join.runs() || notice.workers.iter().any(rouses));
        self.lead_run.owed |= asks;
        Ok(route)
    }

    fn inject_report(
        &mut self,
        lead: &mut JsonSession,
        notice: &Notice,
        text: Text,
    ) -> Result<NoticeRoute, ManagedFault> {
        let framed = match text {
            Text::Framed(framed) => Some(*framed),
            Text::Plain => None,
            Text::Sent => return Ok(NoticeRoute::Mailbox),
        };
        let delivered = framed.and_then(|mut framed| {
            framed.message.extra.insert(
                "source".into(),
                json!({"kind": "app", "producer": "managed-team-settlement"}),
            );
            self.mailbox
                .deliver::<ManagedFault>(framed, |message| {
                    lead.inject_message(message).map(|_| ()).map_err(Into::into)
                })
                .ok()
                .map(|record| self.timeline.observing().then(|| record.clone()))
        });
        if let Some(observed) = delivered {
            if let Some(record) = observed {
                self.timeline.message_accepted(record);
            }
            return Ok(NoticeRoute::Mailbox);
        }
        let message = self.identity.unframed_notice(notice.text.clone())?;
        lead.inject_message(message)?;
        Ok(NoticeRoute::Injection)
    }

    pub(in crate::run_engine::session::team_sessions) fn has_reports_for_running_lead(&self) -> bool {
        !self.closing
            && !self.notices.is_empty()
            && !self
                .notices
                .next_workers()
                .filter_map(|name| self.address(name))
                .any(|member| self.lead_run.spawned.contains(&member))
    }

    /// A reply that takes time leaves the reports of its own workers time to arrive.
    pub(in crate::run_engine::session::team_sessions) fn pace_reports(&mut self, slow: bool) {
        if slow {
            self.lead_run.spawned.clear();
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn requested_model(
        &mut self,
        member: super::MemberId,
        stamp: &Stamp,
    ) {
        if member == super::MemberId::LEAD {
            self.lead_run.spawned.clear();
            self.notices.forget_places();
        }
        self.timeline.model(member, stamp);
        self.progress_activity(member, stamp);
    }

    pub(super) fn deliver_to_lead(
        &mut self,
        lead: &mut JsonSession,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        let delivers = !self.notices.is_empty();
        while !self.notices.is_empty() {
            self.deliver_next_notice(lead, stamp)?;
        }
        self.lead_run.report_wake &= delivers;
        if !self.sends_through_host() {
            self.announce_report_wake(stamp);
        }
        Ok(())
    }

    pub(super) fn announce_report_wake(&mut self, stamp: Option<&Stamp>) {
        if std::mem::take(&mut self.lead_run.report_wake)
            && let Some(stamp) = stamp
        {
            self.timeline.wake(WakeReason::Settlement, stamp);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn deliver_next_notice(
        &mut self,
        lead: &mut JsonSession,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        let remaining = {
            // A worker that still waits for its setup has not joined the team yet.
            // While the lead runs, a worker that needs no callback has joined before the lead reads this.
            let prompt = self.prompt_setup && lead.active.is_some();
            let joined = |id| {
                prompt && self.members.starts_now(id)
                    || member_id(id).is_ok_and(|member| !self.timeline.awaits_admission(member))
            };
            // A worker of this notice can work again already. The notice does not name it twice.
            let others = |name: &&str| !self.notices.next_workers().any(|worker| worker == *name);
            let names = self.members.remaining(joined).filter(others).collect::<Vec<_>>();
            (!names.is_empty())
                .then(|| serde_json::to_string(&names))
                .transpose()
                .map_err(WireFault::Output)?
        };
        let (count, notice) = self
            .notices
            .prepare(remaining.as_deref(), self.limits.message_bytes)
            .map_err(WireFault::Output)?;
        let Some(notice) = notice else {
            self.notices.commit(count);
            return Ok(());
        };
        if self.sends_through_host()
            && let Some(stamp) = stamp
        {
            self.stage_report(notice, (stamp, lead.active.is_some()))?;
        } else {
            let route = self.deliver_report(lead, &notice, stamp)?;
            self.lead_received.extend(notice.settlements).map_err(WireFault::Run)?;
            self.timeline.notice((notice.workers, route), stamp);
        }
        self.notices.commit(count);
        Ok(())
    }
}
