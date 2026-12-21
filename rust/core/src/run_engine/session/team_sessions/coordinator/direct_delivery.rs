//! Reserve the mailbox publication until a supplied delivery capability returns.
use super::super::JsonTeamSessions;
use super::{Fault, ManagedFault, MemberId, WireFault, decode, encode};
use crate::run_engine::session::Stamp;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    member: MemberId,
    accepted: bool,
    stamp: Stamp,
}

impl JsonTeamSessions {
    pub fn finish_direct_delivery(&mut self, packet: &str) -> Result<String, ManagedFault> {
        let Delivery {
            member,
            accepted,
            stamp,
        } = decode(packet)?;
        let task = self
            .0
            .deliveries
            .remove(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if !accepted || owner.closing {
            return self.0.reject_delivery(
                member,
                &stamp,
                ManagedFault::Argument {
                    code: "TEAM_SPAWN_SETUP_FAILED",
                    message: "Worker message delivery failed".into(),
                },
            );
        }
        if let Err(error) = owner.publish_task(task) {
            return self.0.reject_delivery(member, &stamp, error);
        }
        if !owner.worker_factory_effects {
            owner.timeline.accept_spawn(member, Some(&stamp));
        }
        let dependency = owner.stage_dependency(member, &stamp)?;
        Ok(encode(
            &serde_json::json!({ "timeline":owner.take_timeline()?, "dependency":dependency }),
        )?)
    }
}
