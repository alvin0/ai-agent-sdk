//! Publish a validated team member step and retain its terminal settlement facts.
use super::super::local_loop::Drive;
use super::{JsonSession, JsonTeamSessions, ManagedFault, MemberId, Replies, Shape, Stamp, Step, WorkerTerminal};

impl JsonTeamSessions {
    pub(super) fn publish_member(
        &mut self,
        (member, session): (MemberId, &mut JsonSession),
        (step, stamp, opening): (Step, Stamp, Option<Stamp>),
        output: &mut impl Replies,
    ) -> Result<Option<(WorkerTerminal, Stamp)>, ManagedFault> {
        let drive = self.prepare_drive((member, session), step, (&stamp, opening.is_some()))?;
        let Drive {
            mut step,
            opening: start,
            delivery,
            waiting,
        } = drive;
        let mut terminal = None;
        let mut observed_terminal = None;
        let mut requested_model = false;
        let settled_at = stamp.clone();
        if let Some(managed) = &mut self.0.managed {
            managed.record_progress_tools(member, &step.effects, &settled_at);
        }
        let managed = self.0.managed.as_ref();
        let run_id = opening
            .as_ref()
            .zip(session.active.as_ref())
            .map(|(_, run)| run.run_id.clone());
        let timeout_ms = self.worker_timeout(member, session);
        session.prepare_terminal_history(&mut step)?;
        // The lead program captured the visible controls with their live definitions.
        // A second set of schemas would re-expose hidden tools and duplicate the rest.
        let in_program = member == MemberId::LEAD
            && session
                .active
                .as_ref()
                .is_some_and(|active| active.run.programs.is_some() && active.run.capture_request_catalog);
        let append = managed.filter(|_| !in_program);
        capture_model_controls(managed, member, session, &step);
        let parked = waiting.is_some();
        let (observed, private) = audience(session, member, managed);
        let emit = |publication: crate::run_engine::session::publication::Publication<'_>| {
            if managed.is_some() || self.0.detached_lead.is_some() {
                terminal = publication.worker_terminal();
                observed_terminal = publication.team_terminal();
                requested_model = publication.dispatched_model();
            }
            let shape = Shape::for_wave(private, append, waiting, &publication);
            output.member(member, publication, shape)
        };
        let result = if observed && !parked {
            session.observed_publish(step, (stamp, start, delivery), emit)
        } else {
            session.publish(step, (stamp, delivery), emit)
        };
        if let Err(error) = result {
            output.failure(member, error)?;
        } else {
            self.report_member(
                (member, run_id),
                (opening.as_ref(), &settled_at),
                (requested_model, observed_terminal),
            );
        }
        Ok(terminal.map(|mut outcome| {
            outcome.timeout_ms = timeout_ms;
            (outcome, settled_at)
        }))
    }

    fn report_member(
        &mut self,
        (member, run_id): (MemberId, Option<String>),
        (opening, settled_at): (Option<&Stamp>, &Stamp),
        (requested_model, observed_terminal): (bool, Option<super::super::timeline::Terminal>),
    ) {
        if let Some(managed) = self.0.managed.as_mut() {
            if let Some(stamp) = opening {
                let sender = (member != MemberId::LEAD && managed.timeline.observing()).then(|| managed.lead_sender());
                managed.timeline.start(member, stamp, (run_id, sender));
                managed.progress_started(member, stamp);
            }
            if requested_model {
                managed.requested_model(member, settled_at);
            }
            if let Some(terminal) = observed_terminal {
                managed.run_finished(member, terminal, settled_at);
            }
        } else if let Some((_, timeline)) = &mut self.0.detached_lead {
            timeline.report_lead(opening.zip(run_id), (requested_model, observed_terminal), settled_at);
        }
    }

    fn prepare_drive(
        &mut self,
        (member, session): (MemberId, &mut JsonSession),
        step: Step,
        clock: (&Stamp, bool),
    ) -> Result<Drive, ManagedFault> {
        let mut drive = self.0.drive_local((member, session), step, clock)?;
        if member == MemberId::LEAD
            && let Some(managed) = &mut self.0.managed
        {
            managed.manage_lead_completion(session, &mut drive.step)?;
        }
        Ok(drive)
    }

    pub(super) fn worker_timeout(&self, member: MemberId, session: &JsonSession) -> Option<u32> {
        if member == MemberId::LEAD
            || session.active.as_ref()?.caller_abort.as_deref() != Some(super::super::resident::WORKER_TIMEOUT_CODE)
        {
            return None;
        }
        self.0.managed.as_ref()?.worker_timeout_ms
    }
}

fn audience(
    session: &JsonSession,
    member: MemberId,
    managed: Option<&super::super::coordinator::Coordinator>,
) -> (bool, bool) {
    let Some(active) = &session.active else {
        return (false, false);
    };
    // The team tells its observers how a run ended that a message started.
    let private = member != MemberId::LEAD
        && managed.is_some_and(|owner| owner.live_settlement() && !owner.answers_message(member))
        && active.stream.is_none();
    (active.observation.is_some(), private)
}

fn capture_model_controls(
    managed: Option<&super::super::coordinator::Coordinator>,
    member: MemberId,
    session: &mut JsonSession,
    step: &Step,
) {
    if let (Some(managed), Some(active)) = (managed, session.active.as_mut())
        && step
            .effects
            .iter()
            .any(|effect| matches!(effect, crate::run_engine::Effect::Model { .. }))
    {
        if let Some(stream) = &active.stream {
            stream.team_tools(managed.model_tools(member).map(|schema| schema.name.clone()));
        }
        active.run.team_controls = managed.offered_controls(member);
    }
}
