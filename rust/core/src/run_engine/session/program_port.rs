//! Narrow carrier calls for a program running inside the active session.
use super::{Active, JsonSession, Stamp, WireFault};
use crate::run_engine::{
    EffectId, Fault,
    program::{self, Runtime},
    session_stream::ProgramTrace,
};

fn release((packet, retire): (String, bool)) -> String {
    if retire {
        format!(r#"{{"kind":"retireAround","output":{packet}}}"#)
    } else {
        packet
    }
}

impl JsonSession {
    pub fn open_exclusive_program(&mut self, id: u32) -> Result<String, WireFault> {
        let active = self.active.as_mut().ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let port = active
            .run
            .open_exclusive_program(EffectId(id))
            .map_err(WireFault::Run)?;
        crate::run_engine::wire::encode(&port)
    }

    /// The answer to a program that still runs after its session closed.
    pub fn closed_program_child() -> Result<String, WireFault> {
        program::cancelled()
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
            return program::cancelled();
        };
        let Some(port) = active.run.programs.as_deref_mut() else {
            return program::cancelled();
        };
        let visible = active.observation.is_some() || active.stream.is_some();
        let stamp: Option<Stamp> = stamp.filter(|_| visible).map(super::decode).transpose()?;
        let before = stamp
            .as_ref()
            .and_then(|_| port.active_trace(id))
            .map(|(_, child, _)| child.to_owned());
        let (mut packet, retire) = port.resume_child(id, input)?;
        let approval = port.take_approval(id);
        if let Some(status) = approval.answered {
            active.run.approval_operations.record(status);
        }
        if let Some(stamp) = stamp {
            let ended = before
                .filter(|_| port.active_trace(id).is_none())
                .map(|child| (child, port.ending(id)));
            let changes: Vec<ProgramTrace<'_>> = [
                approval.answered.map(ProgramTrace::Answered),
                ended
                    .as_ref()
                    .map(|(child, ending)| ProgramTrace::Close((child, ending))),
                approval.asked.as_deref().map(ProgramTrace::Asked),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !changes.is_empty() {
                packet = active.publish_program(id, &changes, (&stamp, packet))?;
            }
        }
        Ok(release((packet, retire)))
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
            Ok(format!(r#"{{"kind":"streamed","output":{output}}}"#))
        } else {
            Ok(output)
        }
    }
}
