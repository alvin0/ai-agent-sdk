//! Admit the result of an actual user worker factory before dispatching a model.
use super::super::worker_setup::continuations::Attempt;
use super::super::{
    JsonTeamSessions,
    worker_setup::{Outcome, Receipt, SetupId, SkillSelection, Source},
};
use super::{Fault, ManagedFault, MemberId, Status, WireFault, decode, worker_id};
use crate::run_engine::session::Stamp;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

mod provision;
mod typed;
mod view;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Setup {
    #[serde(skip_serializing_if = "Option::is_none")]
    select: Option<crate::run_engine::host_executor::WireAction<Source, [(); 0]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    definition: Option<Definition>,
    id: SetupId,
    request: crate::run_engine::session::managed_request::Resolved,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout_ms: Option<u32>,
}

#[derive(Serialize)]
struct Definition {
    id: String,
    name: String,
    instructions: String,
}

fn specialize(instructions: &mut String, specialty: Option<&str>) {
    if let Some(value) = specialty {
        instructions.push_str(" Your specialization is: ");
        instructions.push_str(value);
        instructions.push('.');
    }
}

impl super::Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn specialize(
        &self,
        member: MemberId,
        instructions: &mut String,
    ) {
        if let Ok(id) = worker_id(member) {
            specialize(instructions, self.members.specialty(id));
        }
    }
}

impl Started {
    fn definition(&self, name: &str, specialty: Option<&str>) -> Option<Definition> {
        let mut instructions = match self.source {
            Some(Source::Factory) | None => return None,
            Some(Source::Worker) => self.worker.clone()?,
            Some(Source::Lead | Source::Template) => self.lead.clone()?,
        };
        specialize(&mut instructions, specialty);
        Some(Definition {
            id: name.to_owned(),
            name: name.to_owned(),
            instructions,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Started {
    lead: Option<String>,
    worker: Option<String>,
    source: Option<Source>,
    member: MemberId,
    stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Finished {
    member: MemberId,
    id: SetupId,
    stamp: Stamp,
    outcome: Receipt,
    #[serde(default)]
    drive: serde_json::Value,
}

struct Granted {
    agent_id: String,
    use_lead_tools: bool,
    skill_selection: Option<SkillSelection>,
    tool_scope: Option<super::roles::Scope>,
    mail: Option<super::caller_mail::Send>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ready {
    driver: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    launch: Option<super::roles::Launch>,
    settlement: serde_json::Value,
    agent_id: String,
    use_lead_tools: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    skill_selection: Option<SkillSelection>,
    worker: Box<RawValue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_scope: Option<super::roles::Scope>,
    /// The task, when the sender of the host has to deliver it. The worker is ready only after that.
    #[serde(skip_serializing_if = "Option::is_none")]
    mail: Option<super::caller_mail::Send>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum ResultStep<R = Granted> {
    Ready(Box<R>),
    Failed {
        message: String,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        expired: bool,
    },
    Cancelled,
    Stale,
}

#[derive(Serialize)]
#[serde(tag = "status", content = "value", rename_all = "camelCase")]
enum Row<T> {
    Accepted(T),
    Rejected { message: String },
}

impl ResultStep {
    fn attempt(&self, team: &super::TeamRun) -> Option<Attempt> {
        match self {
            Self::Ready(ready) => ready.mail.is_none().then_some(Attempt::Admitted),
            Self::Stale => None,
            Self::Failed { message, expired } => {
                // A spawn tool owns the factory deadline. Direct spawns and
                // batch rows keep the member error instead of a tool error.
                let deadline = team
                    .managed
                    .as_ref()
                    .filter(|_| *expired)
                    .and_then(|owner| owner.spawn_timeout_ms)
                    .and_then(|ms| crate::run_engine::tool_deadline::BodyDeadline::new(f64::from(ms)));
                Some(Attempt::Failed {
                    message: message.clone(),
                    deadline,
                })
            }
            Self::Cancelled => Some(Attempt::Cancelled),
        }
    }
}

// Each accepted input produces exactly one row with the original address.
// Check uniqueness before mutating the setup ledger, including on reentry.
fn unique(members: impl Iterator<Item = MemberId>) -> Result<(), ManagedFault> {
    let mut seen = std::collections::BTreeSet::new();
    for member in members {
        if !seen.insert(member) {
            return Err(ManagedFault::Roster {
                code: "TEAM_WORKER_NOT_READY",
                message: "Invalid Rust worker setup receipt batch".into(),
            });
        }
    }
    Ok(())
}

impl JsonTeamSessions {
    pub fn begin_worker_setups(&mut self, input: &str) -> Result<String, ManagedFault> {
        let requests = decode::<Vec<Started>>(input)?;
        unique(requests.iter().map(|row| row.member))?;
        let results = requests
            .into_iter()
            .map(|start| {
                let member = start.member;
                let result = match self.reserve_worker_setup(start) {
                    Ok(setup) => Row::Accepted(setup),
                    Err(error) => Row::Rejected {
                        message: error.to_string(),
                    },
                };
                (member, result)
            })
            .collect::<Vec<_>>();
        self.publish_wait_boundary(&results, Vec::new())
    }

    fn reserve_worker_setup(&mut self, start: Started) -> Result<Setup, ManagedFault> {
        let member = start.member;
        let stamp = &start.stamp;
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = worker_id(member)?;
        let available = matches!(owner.members.status(worker), Some(Status::Pending | Status::Running));
        if owner.closing || !owner.worker_factory_effects || !available {
            return Err(ManagedFault::Roster {
                code: "TEAM_WORKER_NOT_READY",
                message: "worker setup requires a reserved worker".into(),
            });
        }
        let request = owner.members.resolved_request(worker)?;
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let timeout_ms = owner.spawn_timeout_ms;
        let source = match start.source {
            Some(Source::Template) if request.specialty.is_some() => Some(Source::Lead),
            other => other,
        };
        let id = self
            .0
            .setups
            .reserve(member, (stamp.monotonic_ms, timeout_ms), source)
            .map_err(WireFault::Run)?;
        owner.timeline.start_spawn(member, Some(stamp));
        Ok(Setup {
            definition: start.definition(&request.name, request.specialty.as_deref()),
            select: source.map(|source| crate::run_engine::host_executor::WireAction::call(source, [])),
            id,
            request,
            timeout_ms,
        })
    }

    pub fn finish_worker_setups(&mut self, input: &str) -> Result<String, ManagedFault> {
        let receipts = decode::<Vec<Finished>>(input)?;
        unique(receipts.iter().map(|row| row.member))?;
        let mut ready = Vec::new();
        let results = receipts
            .into_iter()
            .map(|receipt| {
                let member = receipt.member;
                let outcome = match self.accept_worker_setup(receipt) {
                    Ok((result, activations)) => {
                        ready.extend(activations);
                        Row::Accepted(result)
                    }
                    Err(error) => Row::Rejected {
                        message: error.to_string(),
                    },
                };
                (member, outcome)
            })
            .collect::<Vec<_>>();
        self.publish_wait_boundary(&results, ready)
    }

    fn accept_worker_setup(&mut self, finished: Finished) -> Result<(ResultStep<Ready>, Vec<MemberId>), ManagedFault> {
        let Finished {
            member,
            id,
            stamp,
            outcome,
            drive,
        } = finished;
        let source = self.0.setups.source(member, id);
        if let Some(runs) = drive.get("leadRuns").and_then(serde_json::Value::as_bool)
            && let Some(owner) = &mut self.0.managed
        {
            owner.note_driver(member, runs);
        }
        let setup = self
            .0
            .setups
            .accept((member, id), stamp.monotonic_ms, outcome)
            .map_err(WireFault::Run)?;
        let (step, ready) = self.apply_setup(member, setup, &stamp)?;
        let attempt = step.attempt(&self.0);
        let mut step = self.publication(member, step)?;
        if let ResultStep::Ready(ready) = &mut step {
            if let Some(owner) = &mut self.0.managed {
                let run = drive.pointer("/first/runId").and_then(serde_json::Value::as_str);
                owner.timeline.prepared(member, &stamp, (run, owner.lead_sender()));
            }
            ready.launch = source.map(|source| super::roles::Launch::new(member, source, &drive));
            ready.driver = super::roles::worker_driver(&drive, ready.tool_scope.as_ref());
        }
        self.complete_setup(member, attempt, &stamp)?;
        Ok((step, ready))
    }

    fn apply_setup(
        &mut self,
        member: MemberId,
        setup: Outcome<super::super::worker_setup::Configured>,
        stamp: &Stamp,
    ) -> Result<(ResultStep, Vec<MemberId>), ManagedFault> {
        match setup {
            Outcome::Ready(config) => self.provision_worker(member, config, stamp),
            Outcome::Failed(message) => self.reject_worker_setup(member, (message, false), stamp),
            Outcome::Expired => {
                self.reject_worker_setup(member, ("The operation was aborted due to timeout".into(), true), stamp)
            }
            Outcome::Cancelled => Ok((ResultStep::Cancelled, Vec::new())),
            Outcome::Stale => Ok((ResultStep::Stale, Vec::new())),
        }
    }

    fn complete_setup(
        &mut self,
        member: MemberId,
        attempt: Option<Attempt>,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        let failed = matches!(attempt, Some(Attempt::Failed { .. }));
        if let Some(attempt) = attempt {
            self.0.setup_finished(member, attempt, stamp)?;
        }
        if failed {
            self.0.discard_failed_setup(member, stamp)?;
        }
        Ok(())
    }

    fn publication(&self, member: MemberId, step: ResultStep) -> Result<ResultStep<Ready>, ManagedFault> {
        let granted = match step {
            ResultStep::Ready(data) => data,
            ResultStep::Cancelled => return Ok(ResultStep::Cancelled),
            ResultStep::Stale => return Ok(ResultStep::Stale),
            ResultStep::Failed { message, expired } => return Ok(ResultStep::Failed { message, expired }),
        };
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = owner
            .members
            .worker(worker_id(member)?)
            .ok_or(super::RosterFault::UnknownWorker)?;
        let worker = serde_json::value::to_raw_value(worker).map_err(WireFault::Output)?;
        Ok(ResultStep::Ready(Box::new(Ready {
            driver: serde_json::Value::Null,
            launch: None,
            settlement: crate::team::host_ports::ready_settlement(),
            agent_id: granted.agent_id,
            use_lead_tools: granted.use_lead_tools,
            skill_selection: granted.skill_selection,
            worker,
            tool_scope: granted.tool_scope,
            mail: granted.mail,
        })))
    }

    fn reject_worker_setup(
        &mut self,
        member: MemberId,
        (message, expired): (String, bool),
        at: &Stamp,
    ) -> Result<(ResultStep, Vec<MemberId>), ManagedFault> {
        let ready = self.refuse_worker(member, message.clone(), at)?;
        Ok((ResultStep::Failed { message, expired }, ready))
    }
}

#[test]
fn setup_addresses_are_unique_before_mutation() {
    assert!(unique([MemberId(1), MemberId(2), MemberId(1)].into_iter()).is_err());
    assert!(unique([MemberId(2), MemberId(1)].into_iter()).is_ok());
}
