//! Admit report notices to the audit mailbox without changing their model source.
use super::{Coordinator, JsonSession, ManagedFault, MemberId, Stamp, WireFault};
use crate::{
    run_engine::session::team_sessions::{
        mailbox::{Delivery, Input},
        timeline::NoticeRoute,
    },
    team::settlement_queue::Notice,
};
use serde_json::json;

impl Coordinator {
    pub(super) fn deliver_report(
        &mut self,
        lead: &mut JsonSession,
        notice: &Notice,
        stamp: Option<&Stamp>,
    ) -> Result<NoticeRoute, ManagedFault> {
        let framed = stamp.zip(self.address(&notice.sender)).and_then(|(stamp, sender)| {
            self.frame_message(
                (sender, MemberId::LEAD),
                (Input::Text(notice.text.clone()), Delivery::Quiet),
                &stamp.at,
            )
            .ok()
        });
        self.dispatch_report(lead, notice, framed)
    }

    pub(super) fn dispatch_report(
        &mut self,
        lead: &mut JsonSession,
        notice: &Notice,
        framed: Option<super::super::mailbox::Prepared>,
    ) -> Result<NoticeRoute, ManagedFault> {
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

    pub(super) fn deliver_to_lead(
        &mut self,
        lead: &mut JsonSession,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        if !self.notices.pending() {
            return Ok(());
        }
        let remaining = {
            let names = self.members.remaining().collect::<Vec<_>>();
            (!names.is_empty())
                .then(|| serde_json::to_string(&names))
                .transpose()
                .map_err(WireFault::Output)?
        };
        while self.notices.pending() {
            let (count, notice) = self
                .notices
                .prepare(remaining.as_deref(), self.message_byte_limit)
                .map_err(WireFault::Output)?;
            let Some(notice) = notice else {
                self.notices.commit(count);
                continue;
            };
            if self.caller_mail.is_some()
                && let Some(stamp) = stamp
            {
                self.stage_report(notice, stamp)?;
                self.notices.commit(count);
                continue;
            }
            let route = self.deliver_report(lead, &notice, stamp)?;
            self.lead_received.extend(notice.settlements).map_err(WireFault::Run)?;
            self.timeline.notice((notice.workers, route), stamp);
            self.notices.commit(count);
        }
        Ok(())
    }
}
