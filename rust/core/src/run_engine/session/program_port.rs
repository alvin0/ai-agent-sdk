//! Narrow carrier calls for a program running inside the active session.
use super::{Active, JsonSession, Stamp, WireFault};
use crate::run_engine::{
    EffectId, Fault,
    program::{self, Runtime},
    session_stream::ProgramTrace,
};

impl JsonSession {
    pub fn open_exclusive_program(&mut self, id: u32) -> Result<String, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let port = active
            .run
            .open_exclusive_program(EffectId(id))
            .map_err(WireFault::Run)?;
        crate::run_engine::wire::encode(&port)
    }

    /// The answer to a program that still runs after its session closed. A nested call of
    /// it can end even later, with this reply.
    pub fn closed_program_child(reply: Option<&str>) -> Result<String, WireFault> {
        reply.map_or_else(program::cancelled, program::gone)
    }

    pub fn start_program_child(&mut self, id: u32, input: &str, stamp: Option<&str>) -> Result<String, WireFault> {
        let id = EffectId(id);
        let Some(active) = self.active.as_mut() else {
            return program::cancelled();
        };
        let Some(port) = active.run.programs.as_deref_mut() else {
            return program::cancelled();
        };
        let Some(stamp) = stamp.filter(|_| active.observation.is_some() || active.stream.is_some()) else {
            return port.begin_child(id, input);
        };
        let stamp: Stamp = super::decode(stamp)?;
        let child_already_active = port.active_trace(id).is_some();
        let packet = port.begin_child(id, input)?;
        let transition = (!child_already_active).then(|| port.active_trace(id)).flatten();
        if let Some((parent, child, name)) = transition {
            let trace = (parent.to_owned(), child.to_owned(), name.to_owned());
            let arguments = active.stream.as_ref().and_then(|_| program::argument_text(input));
            let open = ProgramTrace::Open((&trace.0, &trace.1, &trace.2), arguments);
            return active.publish_program(id, &[open], (&stamp, packet));
        }
        Ok(packet)
    }

    pub fn resume_program_child(&mut self, id: u32, input: &str, stamp: Option<&str>) -> Result<String, WireFault> {
        let id = EffectId(id);
        let Some(active) = self.active.as_mut() else {
            return program::gone(input);
        };
        let Some(port) = active.run.programs.as_deref_mut() else {
            return program::gone(input);
        };
        let visible = active.observation.is_some() || active.stream.is_some();
        let stamp: Option<Stamp> = stamp.filter(|_| visible).map(super::decode).transpose()?;
        let before = port.active_trace(id).map(|(_, child, _)| child.to_owned());
        let mut packet = port.resume_child(id, input)?;
        let trace = active.child_changes(id, before)?;
        if let Some(stamp) = stamp {
            let changes = trace.events();
            if !changes.is_empty() {
                packet = active.publish_program(id, &changes, (&stamp, packet))?;
            }
        }
        Ok(packet)
    }

    pub fn observe_program_child(&mut self, id: u32, input: &str) -> Result<String, WireFault> {
        self.active
            .as_mut()
            .and_then(|active| active.observation.as_deref_mut())
            .ok_or(WireFault::Run(crate::run_engine::Fault::CompletionOrder))?
            .program_observed(EffectId(id), input)
    }

    pub fn load_program_result(&mut self, id: u32, input: &str) -> Result<String, WireFault> {
        match self.program_port() {
            Some(port) => port.load(EffectId(id), input),
            None => program::nothing_retained(),
        }
    }

    pub fn release_program_result(&mut self, id: u32, handle: &str) -> Result<bool, WireFault> {
        match self.program_port() {
            Some(port) => port.release(EffectId(id), handle),
            None => Ok(false),
        }
    }

    fn program_port(&mut self) -> Option<&mut Runtime> {
        self.active
            .as_mut()
            .and_then(|active| active.run.programs.as_deref_mut())
    }
}

impl Active {
    fn publish_program(
        &mut self,
        id: EffectId,
        changes: &[ProgramTrace<'_>],
        (stamp, output): (&Stamp, String),
    ) -> Result<String, WireFault> {
        let mut ready = false;
        for change in changes {
            match self
                .stream
                .as_ref()
                .map(|stream| stream.program_trace(*change, &stamp.at))
                .transpose()
            {
                Ok(published) => ready |= published == Some(true),
                Err(WireFault::Run(Fault::EventBufferOverflow)) => self.maintenance_overflow = true,
                Err(fault) => return Err(fault),
            }
        }
        let output = match &mut self.observation {
            Some(observer) => observer.program_changed(id, changes, (stamp, output))?,
            None => output,
        };
        if ready {
            // Both the observer and the program port produce complete JSON
            // packets. Embed that value directly, without quoting it again.
            let notification = if matches!(
                changes.last(),
                Some(ProgramTrace::Asked(crate::run_engine::Event::ApprovalRequest { .. }))
            ) {
                // The policy may resume immediately, but an outstanding request
                // must still reach a reader that will answer it.
                r#""notification":"hold","#
            } else {
                ""
            };
            Ok(format!(r#"{{"kind":"streamed",{notification}"output":{output}}}"#))
        } else {
            Ok(output)
        }
    }
}

pub(super) struct ChildChanges {
    hooks: Vec<crate::run_engine::Event>,
    approval: program::Approval,
    ended: Option<(String, program::Ending)>,
}

impl ChildChanges {
    pub(super) fn events(&self) -> Vec<ProgramTrace<'_>> {
        self.hooks
            .iter()
            .map(ProgramTrace::Hook)
            .chain(
                [
                    self.approval.answered.as_ref().map(ProgramTrace::Answered),
                    self.ended
                        .as_ref()
                        .map(|(child, ending)| ProgramTrace::Close((child, ending))),
                    self.approval.asked.as_ref().map(ProgramTrace::Asked),
                ]
                .into_iter()
                .flatten(),
            )
            .collect()
    }
}

impl Active {
    pub(super) fn child_changes(&mut self, id: EffectId, before: Option<String>) -> Result<ChildChanges, WireFault> {
        let port = self
            .run
            .programs
            .as_deref_mut()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let approval = port.take_approval(id);
        let ended = before
            .filter(|_| port.active_trace(id).is_none())
            .map(|child| (child, port.ending(id)));
        if let Some(wait) = &approval.answered {
            self.run.hear_answer(wait);
        }
        if let Some((_, ending)) = &ended {
            self.run.count_child(ending);
        }
        // A program can wait indefinitely on the next action. Publish each
        // child wave with that action, before any subsequent approval request.
        let mut step = crate::run_engine::Step::default();
        if self.stream.is_some() {
            self.run.deliver_child_hooks(&mut step).map_err(WireFault::Run)?;
        }
        Ok(ChildChanges {
            hooks: step.events,
            approval,
            ended,
        })
    }
}
