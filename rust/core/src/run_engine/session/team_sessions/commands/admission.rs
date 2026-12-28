//! Use the same admission and resume protocol for owned and stand-alone sessions.
use super::{
    Command, JsonSession, JsonTeamSessions, ManagedFault, MemberId, Stamp, WorkerTerminal, append_failure, write_member,
};
use crate::run_engine::{Fault, RunEvents, session::publication::Publication, wire::WireFault};

impl JsonTeamSessions {
    pub(super) fn prepare_command(
        &self,
        session: &mut JsonSession,
        command: Command,
        output: &mut String,
    ) -> Result<Option<Command>, WireFault> {
        let Command::Resume { member, input } = command else {
            return Ok(Some(command));
        };
        let prepared = session.prepare_usage(input, |wave| {
            write_member(output, member, wave.protected_json()?, (None, None))
        })?;
        Ok(prepared.continue_value().map(|input| Command::Resume { member, input }))
    }

    pub(super) fn admit_member(
        &mut self,
        command: Command,
        (session, queue): (&mut JsonSession, Option<RunEvents>),
        output: &mut String,
    ) -> Result<Option<(WorkerTerminal, Stamp)>, ManagedFault> {
        let member = command.member();
        let timeout_ms = self.worker_timeout(member, session);
        let stamp = match &command {
            Command::Start { input, .. } => input.stamp.clone(),
            Command::Resume { input, .. } => input.stamp.clone(),
            Command::Abort { input, .. } => input.stamp.clone(),
            _ => return Err(WireFault::Run(Fault::CompletionKind).into()),
        };
        let mut managed = self.0.managed.as_mut();
        if let (Some(owner), Command::Start { input, .. }) = (managed.as_deref_mut(), &command) {
            let sender = (member != MemberId::LEAD && owner.timeline.observing()).then(|| owner.lead_sender());
            owner
                .timeline
                .start(member, &stamp, (Some(input.run_id.clone()), sender));
            owner.progress_started(member, &stamp);
        }
        let emit = |publication: Publication<'_>| {
            let terminal = publication.worker_terminal();
            let schemas = managed.as_deref().filter(|_| publication.model_request());
            write_member(output, member, publication.protected_json()?, (schemas, None))?;
            record_activity(managed, member, &stamp, &publication);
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
            Ok(outcome) => Ok(outcome),
            Err(error) => {
                append_failure(output, member, error)?;
                Ok(None)
            }
        }
    }
}

fn record_activity(
    managed: Option<&mut super::super::coordinator::Coordinator>,
    member: MemberId,
    stamp: &Stamp,
    publication: &Publication<'_>,
) {
    let Some(owner) = managed else { return };
    if publication.dispatched_model() {
        owner.timeline.model(member, stamp);
        owner.progress_activity(member, stamp);
    }
    if let Some(end) = publication.team_terminal() {
        owner.run_finished(member, end, stamp);
    }
}
