//! Use the same admission and resume protocol for owned and stand-alone sessions.
use super::{Command, JsonSession, JsonTeamSessions, ManagedFault, MemberId, Replies, Shape, Stamp, WorkerTerminal};
use crate::run_engine::{Fault, RunEvents, session::publication::Publication, wire::WireFault};

impl JsonTeamSessions {
    // A lead waiting for the report consumes a refusal with its spawn result.
    // A standalone spawn has already returned its admission to the caller.
    // Only the first invocation of a managed port acknowledges rejection
    // with FailStart. Later generations finish through their own mail receipts.
    fn awaits_rejection(&self, member: MemberId) -> bool {
        member != MemberId::LEAD
            && self.0.driving.contains(&member)
            && self
                .0
                .managed
                .as_ref()
                .filter(|owner| !owner.rouses(member))
                .and_then(|owner| owner.worker_generation(member))
                == Some(Default::default())
    }

    pub(super) fn reject_start(
        &mut self,
        member: MemberId,
        input: super::codec::StartFailure,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let refusal = self
            .0
            .sessions
            .get_mut(&member)
            .and_then(|session| session.lifecycle.as_mut())
            .and_then(|host| host.refused_member.take());
        if let Some(outcome) = refusal {
            return self.settle_command(member, Some((*outcome, input.stamp)));
        }
        self.0.fail_start(member, input.message, &input.stamp)
    }

    pub(super) fn prepare_command(
        &self,
        session: &mut JsonSession,
        command: Command,
        output: &mut impl Replies,
    ) -> Result<Option<Command>, WireFault> {
        let Command::Resume { member, input } = command else {
            return Ok(Some(command));
        };
        let prepared = session.prepare_usage(input, |wave| output.member(member, wave, Shape::default()))?;
        Ok(prepared.continue_value().map(|input| Command::Resume { member, input }))
    }

    pub(super) fn admit_member(
        &mut self,
        command: Command,
        (session, queue): (&mut JsonSession, Option<RunEvents>),
        output: &mut impl Replies,
    ) -> Result<Option<(WorkerTerminal, Stamp)>, ManagedFault> {
        let member = command.member();
        let timeout_ms = self.worker_timeout(member, session);
        let stamp = admission_stamp(&command)?;
        let mut managed = self.0.managed.as_mut();
        if let (Some(owner), Command::Start { input, .. }) = (managed.as_deref_mut(), &command) {
            let sender = (member != MemberId::LEAD && owner.timeline.observing()).then(|| owner.lead_sender());
            owner
                .timeline
                .start(member, &stamp, (Some(input.run_id.clone()), sender));
            owner.progress_started(member, &stamp);
        }
        let mut refused = false;
        let emit = |publication: Publication<'_>| {
            refused = publication.refused_by_hook();
            let terminal = publication.worker_terminal();
            let schemas = managed.as_deref().filter(|_| publication.model_request());
            let activity = (publication.dispatched_model(), publication.team_terminal());
            output.member(
                member,
                publication,
                Shape {
                    schemas,
                    ..Shape::default()
                },
            )?;
            record_activity(managed, member, &stamp, activity);
            Ok(terminal.map(|mut outcome| {
                outcome.timeout_ms = timeout_ms;
                (outcome, stamp)
            }))
        };
        let result = match command {
            Command::Start { input, .. } => session.begin_lifecycle(input, queue, emit),
            Command::Resume { input, .. } if input.observation.is_some() => session.apply_observation(input, emit),
            Command::Resume { input, .. } => session.resume_member(input, emit),
            Command::Abort { input, .. } => session.abort_member(input, emit),
            _ => Err(WireFault::Run(Fault::CompletionKind)),
        };
        match result {
            Ok(Some((outcome, stamp))) if refused && self.awaits_rejection(member) => {
                if let Some(host) = &mut session.lifecycle {
                    host.refused_member = Some(Box::new(outcome));
                    return Ok(None);
                }
                Ok(Some((outcome, stamp)))
            }
            Ok(outcome) => Ok(outcome),
            Err(error) => {
                output.failure(member, error)?;
                Ok(None)
            }
        }
    }
}

fn record_activity(
    managed: Option<&mut super::super::coordinator::Coordinator>,
    member: MemberId,
    stamp: &Stamp,
    (dispatched, terminal): (bool, Option<super::super::timeline::Terminal>),
) {
    let Some(owner) = managed else { return };
    if dispatched {
        owner.timeline.model(member, stamp);
        owner.progress_activity(member, stamp);
    }
    if let Some(end) = terminal {
        owner.run_finished(member, end, stamp);
    }
}

fn admission_stamp(command: &Command) -> Result<Stamp, WireFault> {
    Ok(match command {
        Command::Start { input, .. } => input.stamp.clone(),
        Command::Resume { input, .. } => input.stamp.clone(),
        Command::Abort { input, .. } => input.stamp.clone(),
        _ => return Err(WireFault::Run(Fault::CompletionKind)),
    })
}
