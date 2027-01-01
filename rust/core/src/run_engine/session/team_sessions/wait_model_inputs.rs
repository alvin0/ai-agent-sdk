//! Pin and resolve worker generations independently of the live roster's current result.
use super::{
    Generation, ManagedFault, MemberId, TeamRun,
    wait_receipts::{End, Frame, Receipts},
    waits::Request,
    worker_setup::continuations::Released,
};
use crate::{
    run_engine::{Fault, session::Stamp, wire::WireFault},
    team::settlement_queue::{Report, Status as ReportStatus},
};
use std::sync::Arc;

pub(super) enum Retirement {
    Settled(Option<Arc<Report>>),
    Expired(Arc<Report>),
    /// The result of a run, while the worker runs again for a late message.
    Interim(Arc<Report>),
    /// The result of a run for a message, while the worker goes on. The lead reads only the last one.
    Passed(Arc<Report>, End),
    Redirected(Arc<Report>),
    Removed,
}

impl Retirement {
    fn outcome(self) -> (End, Option<Arc<Report>>) {
        match self {
            Retirement::Redirected(report) => (End::Settled, Some(report)),
            Retirement::Expired(report) => (End::Expired, Some(report)),
            Retirement::Settled(report) => (End::Settled, report),
            Retirement::Interim(report) => (End::Interim, Some(report)),
            Retirement::Passed(report, end) => (end, Some(report)),
            Retirement::Removed => (End::Removed, None),
        }
    }
}

impl TeamRun {
    /// The waits that are not registered: calls of the host, and joins that the
    /// end of a setup released before they became a wait.
    fn unregistered_waits(&mut self) -> impl Iterator<Item = (MemberId, &mut Request)> {
        let controls = self
            .direct_controls
            .values_mut()
            .map(|(caller, request)| (*caller, request));
        let wakes = self.setup_wakes.iter_mut().map(|(caller, _, wake, _)| (*caller, wake));
        let direct = self
            .direct_setup_wakes
            .iter_mut()
            .map(|((caller, _), wake)| (*caller, wake));
        controls.chain(wakes.chain(direct).filter_map(|(caller, wake)| match wake {
            Released::Join(request) => Some((caller, request)),
            Released::Complete(_) => None,
        }))
    }

    pub(super) fn model_wait_receipts(&self, targets: &[MemberId]) -> Result<Receipts, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let mut running = Vec::with_capacity(targets.len());
        let targets = targets
            .iter()
            .map(|&target| {
                let (current, generations) = owner.model_input_generations(target)?;
                running.push((target, current));
                Ok::<_, ManagedFault>((target, generations))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut receipts = Receipts::new(targets);
        for (target, generation) in running {
            if owner.pending(target) {
                continue;
            }
            let current = self
                .latest_report
                .get(&target)
                .filter(|frame| frame.generation == generation)
                .map(|frame| (frame.order, Arc::clone(&frame.report)));
            receipts.accept(target, generation, current);
        }
        Ok(receipts)
    }

    pub(super) fn retire_input_report(
        &mut self,
        (member, generation): (MemberId, Generation),
        retirement: Retirement,
        stamp: Option<&Stamp>,
    ) -> Result<(), ManagedFault> {
        if let Some(owner) = &mut self.managed {
            owner.retire_input_clock((member, generation));
        }
        // Only waits already holding this generation see a redirect. It cannot replace the new result.
        let waits_only = matches!(retirement, Retirement::Redirected(_) | Retirement::Passed(..));
        let (end, report) = retirement.outcome();
        if end != End::Removed {
            self.next_settlement = self
                .next_settlement
                .checked_add(1)
                .ok_or(WireFault::Run(Fault::IdExhausted))?;
            self.settlement_order.insert(member, self.next_settlement);
        }
        let order = self.next_settlement;
        let evidence = report.as_ref().map(|report| (order, report));
        let interim = report
            .as_ref()
            .filter(|_| end == End::Interim)
            .map(|report| (order, Arc::clone(report)));
        let (ready, mut claimed) = self.waits.settle((member, generation), (evidence, end));
        let preparing = self.preparing.captures().accept((member, generation), evidence, end);
        claimed |= evidence.is_some() && preparing.is_some_and(|caller| caller.owner() == MemberId::LEAD);
        if let Some(stamp) = stamp {
            self.pending_wakes.extend(
                ready
                    .into_iter()
                    .map(|(caller, request)| (caller, request, stamp.clone())),
            );
        } else if !ready.is_empty() {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        for (caller, request) in self.unregistered_waits() {
            let accepted = request.receive((member, generation), evidence, end);
            claimed |= accepted && evidence.is_some() && caller == MemberId::LEAD;
        }
        if waits_only {
            return Ok(());
        }
        // The lead reads the result of a worker that runs again only if it waits for it. A failure always counts.
        let counts = |report: &Arc<Report>| end == End::Settled || !matches!(report.status, ReportStatus::Completed);
        let Some(report) = report.filter(counts) else {
            if let (Some((order, report)), Some(owner)) = (interim, &mut self.managed) {
                owner.hold_report_place(&report.worker, order);
            }
            return Ok(());
        };
        let previous = self.latest_report.insert(
            member,
            Frame {
                generation,
                order,
                report: Arc::clone(&report),
            },
        );
        self.managed
            .as_mut()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .enqueue_report((order, report), claimed, previous.map(|frame| frame.report.id));
        Ok(())
    }
    pub(super) fn release_wait_reports(&mut self, sender: MemberId, receipts: Option<Receipts>) {
        let Some(receipts) = receipts.filter(|_| sender == MemberId::LEAD) else {
            return;
        };
        let unclaimed = receipts.reports().map(|report| report.id).filter(|&id| {
            !self.waits.holds_lead_report(id)
                && !self.preparing.holds_lead_report(id)
                && !self
                    .direct_controls
                    .values()
                    .map(|(caller, request)| (caller, request))
                    .chain(self.pending_wakes.iter().map(|(caller, request, _)| (caller, request)))
                    .any(|(caller, request)| {
                        *caller == MemberId::LEAD
                            && request
                                .receipts
                                .as_ref()
                                .is_some_and(|receipts| receipts.contains_report(id))
                    })
        });
        if let Some(owner) = &mut self.managed {
            for report in unclaimed {
                owner.release_wait_report(report);
            }
        }
    }
}
