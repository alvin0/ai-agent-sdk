//! Publish one ordered batch. Stage worker terminals until all members have
//! advanced, then use the coordinator's admitted policy without a host pause.
use super::{Command, JsonTeamSessions, ManagedFault, WireFault};

impl JsonTeamSessions {
    pub fn apply(&mut self, input: &str) -> Result<String, ManagedFault> {
        let protected = crate::js_json_utf16::encode(input);
        let packets = serde_json::from_str(&protected).map_err(WireFault::Input)?;
        let commands = self.decode_commands(packets)?;
        let replied = !commands.is_empty();
        let staged = self.0.managed.as_ref().is_some_and(|m| m.live_settlement());
        let mut output = String::from("{\"members\":[");
        let mut ready = Vec::new();
        let mut terminals = Vec::new();
        for (index, command) in commands.into_iter().enumerate() {
            if index != 0 {
                output.push(',');
            }
            if let (Command::Start { member, input }, Some(managed)) = (&command, self.0.managed.as_mut()) {
                managed.note_start(*member, input.input.is_some());
            }
            ready.extend(self.apply_command(command, &mut output, staged.then_some(&mut terminals))?);
            ready.append(&mut self.0.newly_ready);
        }
        output.push(']');
        for (member, outcome, stamp) in terminals {
            ready.extend(self.settle_command(member, Some((outcome, stamp)))?);
            ready.append(&mut self.0.newly_ready);
        }
        let woken = self.write_wait_wakes(&mut output, &mut ready)?;
        self.write_update(&mut output, &ready, [replied, woken])?;
        Ok(crate::js_json_utf16::decode_with(output, true))
    }
}
