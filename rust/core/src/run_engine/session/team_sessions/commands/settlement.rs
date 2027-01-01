//! Publish one ordered batch. Stage worker terminals until all members have
//! advanced, then use the coordinator's admitted policy without a host pause.
use super::{Command, JsonTeamSessions, ManagedFault, MemberId, Replies, WireFault};

impl JsonTeamSessions {
    /// Reserve a worker's settlement before opening its stream. Only an acknowledgment
    /// for that generation publishes the result and releases waiting dependents.
    pub(in crate::run_engine::session::team_sessions) fn observe_run(
        &mut self,
        member: MemberId,
        delivered: Option<(super::Stamp, Option<String>)>,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        if member == MemberId::LEAD {
            return Ok(Vec::new());
        }
        let Some((stamp, code)) = delivered else {
            self.0.observations.entry(member).or_default();
            return Ok(Vec::new());
        };
        let mut terminal = self.0.observations.remove(&member).flatten();
        if code.as_deref() == Some(super::super::resident::WORKER_TIMEOUT_CODE)
            && let Some(outcome) = &mut terminal
        {
            outcome.timeout_ms = self.0.managed.as_ref().and_then(|owner| owner.worker_timeout_ms);
        }
        self.settle_command(member, terminal.map(|report| (report, stamp)))
    }

    pub fn apply(&mut self, input: &str) -> Result<String, ManagedFault> {
        let protected = crate::js_json_utf16::encode(input);
        let packets: Vec<super::codec::Packet<'_>> = serde_json::from_str(&protected).map_err(WireFault::Input)?;
        let commands = self.decode_commands(packets)?;
        let replied = !commands.is_empty();
        let mut output = String::from("{\"members\":[");
        let mut ready = self.advance_members(commands, &mut output)?;
        output.push(']');
        let woken = self.write_wait_wakes(&mut output, &mut ready)?;
        self.write_update(&mut output, &ready, [replied, woken])?;
        Ok(crate::js_json_utf16::decode_with(output, true))
    }

    /// Apply a validated batch and commit deferred settlements only after
    /// every command in it has seen its input.
    pub(in crate::run_engine::session::team_sessions) fn advance_members(
        &mut self,
        commands: Vec<Command>,
        output: &mut impl Replies,
    ) -> Result<Vec<MemberId>, ManagedFault> {
        let staged = self.0.managed.as_ref().is_some_and(|m| m.live_settlement());
        let mut ready = Vec::new();
        let mut terminals = Vec::new();
        for (index, command) in commands.into_iter().enumerate() {
            if index != 0 {
                output.separate();
            }
            if let (Command::Start { member, input }, Some(managed)) = (&command, self.0.managed.as_mut()) {
                managed.note_start(*member, input.input.is_some());
            }
            ready.extend(self.apply_command(command, output, staged.then_some(&mut terminals))?);
            ready.append(&mut self.0.newly_ready);
        }
        for (member, outcome, stamp) in terminals {
            ready.extend(self.settle_command(member, Some((outcome, stamp)))?);
            ready.append(&mut self.0.newly_ready);
        }
        Ok(ready)
    }
}
