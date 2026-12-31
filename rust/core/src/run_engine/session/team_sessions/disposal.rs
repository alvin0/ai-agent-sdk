//! The coordinator first reserves every cancellation. Only after the host
//! joins the issued work may it detach the final timeline and free the team.
use super::{Fault, JsonTeamSessions, ManagedFault, MemberId, TeamRun, WireFault};
use crate::run_engine::{session::Stamp, wire::decode};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Capabilities {
    #[serde(default)]
    supplied: bool,
    #[serde(default)]
    progress: bool,
    #[serde(default)]
    worker_lifecycle: bool,
    #[serde(default)]
    factory: bool,
}

// Parse the timestamp directly. Buffering a serde untagged enum loses
// fractional JSON numbers when arbitrary_precision is enabled by a carrier.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    at: String,
    monotonic_ms: f64,
    work: Option<crate::run_engine::work_clock::Sample>,
    host: Option<Capabilities>,
    drained: Option<Vec<MemberId>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Closing {
    reason: Option<&'static str>,
    stop_progress: bool,
    end_members: bool,
    propagate: &'static str,
}

impl From<Capabilities> for Closing {
    fn from(host: Capabilities) -> Self {
        Self {
            reason: (!host.supplied).then_some(super::DISPOSED),
            stop_progress: host.progress,
            end_members: host.worker_lifecycle || host.factory,
            propagate: crate::team::teardown::PROPAGATE,
        }
    }
}

impl TeamRun {
    pub(super) fn release_member(
        &mut self,
        member: MemberId,
        stamp: &Stamp,
        transfer: bool,
    ) -> Result<(), ManagedFault> {
        self.detach_address(member, stamp)?;
        if transfer {
            self.transferred.insert(member);
        }
        Ok(())
    }

    // Query this after transport settlement. An explicit transfer during cancellation still wins.
    pub(super) fn session_ends(&self, mut members: Vec<MemberId>) -> Vec<MemberId> {
        members.retain(|member| !self.transferred.contains(member));
        members
    }

    pub(super) fn transferred_view(&self) -> Result<String, ManagedFault> {
        if self.transferred.is_empty() {
            return Ok("[]".into());
        }
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let workers = owner
            .members
            .workers()
            .filter_map(|(id, worker)| {
                let member = super::coordinator::member_id(id).ok()?;
                self.transferred.contains(&member).then_some(worker)
            })
            .collect::<Vec<_>>();
        Ok(crate::run_engine::wire::encode(&workers)?)
    }
}

impl JsonTeamSessions {
    pub fn begin_dispose(&mut self, input: &str) -> Result<String, ManagedFault> {
        let Request {
            at,
            monotonic_ms,
            work,
            host,
            drained,
        } = decode(input)?;
        if let Some(members) = drained {
            let sessions = self.0.session_ends(members);
            return Ok(crate::run_engine::wire::encode(&sessions)?);
        }
        let stamp = Stamp { at, monotonic_ms, work };
        let plan = host.map(|mut facts| {
            if let Some(owner) = &self.0.managed {
                (facts.progress, facts.factory) = owner.shutdown_effects();
            }
            Closing::from(facts)
        });
        self.0.begin_dispose(&stamp)?;
        self.publish_wait_boundary(&plan, Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::{Closing, Request, decode};

    #[test]
    fn fractional_disposal_clock_is_lossless() -> Result<(), Box<dyn std::error::Error>> {
        for clock in ["100", "105.5", "24.996534"] {
            for factory in [false, true] {
                let plain = format!(r#""at":"now","monotonicMs":{clock}"#);
                let host = format!(r#"{{"progress":false,"workerLifecycle":false,"factory":{factory}}}"#);
                let detached: Request = decode(&format!("{{{plain}}}"))?;
                let attached: Request = decode(&format!(r#"{{{plain},"host":{host}}}"#))?;
                assert_eq!(attached.monotonic_ms.to_bits(), clock.parse::<f64>()?.to_bits());
                assert_eq!(attached.monotonic_ms.to_bits(), detached.monotonic_ms.to_bits());
                assert!(detached.host.is_none());
                let plan = Closing::from(attached.host.ok_or("missing host")?);
                assert_eq!(plan.end_members, factory);
            }
        }
        Ok(())
    }
}
