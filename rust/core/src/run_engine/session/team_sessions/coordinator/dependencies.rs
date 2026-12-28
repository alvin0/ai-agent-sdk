use super::{Coordinator, JsonSession, ManagedFault, MemberId, Stamp, worker_id};
use crate::run_engine::session::team_sessions::mailbox::{Delivery, Input};

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn deliver_dependencies(
        &mut self,
        member: MemberId,
        session: &mut JsonSession,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        if member == MemberId::LEAD {
            return Ok(());
        }
        let worker = worker_id(member)?;
        let Some(summary) = self
            .members
            .dependency_context(worker, self.limits.dependency_report_bytes)?
        else {
            return Ok(());
        };
        let frame = self.frame_message(
            (MemberId::LEAD, member),
            (Input::Text(summary), Delivery::Quiet),
            &stamp.at,
        )?;
        let observing = self.timeline.observing();
        let record = self.deliver_message(frame, |message| session.inject_message(message))?;
        if observing {
            let record = record.clone();
            self.timeline.message_accepted(record);
        }
        Ok(self.members.delivered_dependencies(worker)?)
    }
}

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn dependency_result<'a>(
        &self,
        worker: crate::run_engine::session::managed_queue::WorkerId,
        page: (&'a str, u64),
    ) -> Result<
        crate::run_engine::session::managed_members::dependencies::Page<'a>,
        crate::run_engine::session::managed_members::dependencies::PageFault,
    > {
        self.members
            .dependency_page(worker, page, self.limits.dependency_report_bytes)
    }
}
