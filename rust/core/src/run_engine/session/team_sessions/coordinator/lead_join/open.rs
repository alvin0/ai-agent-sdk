//! Reserve one lead lease, coalescing quiet callers on the current owner.
use super::{Fault, Invocation, InvocationId, JsonTeamSessions, ManagedFault, Synthesis, WireFault, encode};
use serde_json::json;
use std::collections::BTreeSet;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Open {
    Run,
    Quiet,
    Observe,
}

impl JsonTeamSessions {
    pub fn begin_lead_join(&mut self) -> Result<String, ManagedFault> {
        Ok(encode(&self.reserve_join(false)?)?)
    }

    fn reserve_join(&mut self, manual: bool) -> Result<InvocationId, ManagedFault> {
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if managed.closing || managed.lead_join.active.is_some() {
            return Err(WireFault::Run(Fault::AlreadyStarted).into());
        }
        let id = InvocationId(managed.lead_join.next);
        managed.lead_join.next = managed
            .lead_join
            .next
            .checked_add(1)
            .ok_or(WireFault::Run(Fault::IdExhausted))?;
        managed.lead_join.active = Some(Invocation {
            id,
            synthesis: Synthesis::default(),
            admitted: BTreeSet::new(),
            cancelling: Vec::new(),
            observed_notice_revision: managed.lead_received.revision(),
            interim: false,
            manual,
            returned: false,
            timed_out: false,
            failure: None,
        });
        Ok(id)
    }

    pub(super) fn open_join(&mut self, open: Open, running: bool) -> Result<String, ManagedFault> {
        let managed = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let active = &mut managed.lead_join.active;
        let manual = match open {
            Open::Observe => {
                let retain = if let Some(join) = active {
                    join.interim = true;
                    true
                } else {
                    false
                };
                return Ok(encode(&json!({"retain":retain}))?);
            }
            Open::Quiet if active.is_some() => return Ok(encode(&json!({"kind":"join"}))?),
            Open::Run if active.is_some() || running => {
                return Ok(encode(&json!({
                    "kind":"busy","message":"managed lead is already running"
                }))?);
            }
            Open::Run => !managed.automatic_lead,
            Open::Quiet => false,
        };
        let invocation = self.reserve_join(manual)?;
        Ok(encode(
            &json!({"kind":"start","invocation":invocation,"invalid":"Unknown lead join step"}),
        )?)
    }
}
