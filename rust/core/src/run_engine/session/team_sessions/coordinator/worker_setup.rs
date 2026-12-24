//! Admit the result of an actual user worker factory before dispatching a model.
use super::super::worker_setup::continuations::Attempt;
use super::super::{
    JsonTeamSessions,
    worker_setup::{Configured, Outcome, Receipt, SetupId, Source},
};
use super::{Fault, JsonSession, ManagedFault, MemberId, Status, WireFault, decode, worker_id};
use crate::run_engine::{
    ModelFailure, Reason,
    session::{Stamp, managed_members::WorkerTerminal},
};
use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};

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

impl Started {
    fn definition(&self, name: &str, specialty: Option<&str>) -> Option<Definition> {
        let mut instructions = match self.source {
            Some(Source::Factory) | None => return None,
            Some(Source::Worker) => self.worker.clone()?,
            Some(Source::Lead | Source::Template) => self.lead.clone()?,
        };
        if let Some(value) = specialty {
            instructions.push_str(" Your specialization is: ");
            instructions.push_str(value);
            instructions.push('.');
        }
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

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum ResultStep {
    Ready {
        driver: serde_json::Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        launch: Option<super::roles::Launch>,
        settlement: serde_json::Value,
        agent_id: String,
        use_lead_tools: bool,
        worker: Box<RawValue>,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool_scope: Option<super::roles::Scope>,
    },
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
    fn attempt(&self) -> Option<Attempt> {
        match self {
            Self::Ready { .. } => Some(Attempt::Admitted),
            Self::Failed { message, .. } => Some(Attempt::Failed(message.clone())),
            Self::Cancelled => Some(Attempt::Cancelled),
            Self::Stale => None,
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
        owner.timeline.start_spawn(member, Some(stamp), true);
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

    fn accept_worker_setup(&mut self, finished: Finished) -> Result<(ResultStep, Vec<MemberId>), ManagedFault> {
        let Finished {
            member,
            id,
            stamp,
            outcome,
            drive,
        } = finished;
        let source = self.0.setups.source(member, id);
        let setup = self
            .0
            .setups
            .accept((member, id), stamp.monotonic_ms, outcome)
            .map_err(WireFault::Run)?;
        let (mut step, ready) = match setup {
            Outcome::Ready(config) => self.provision_worker(member, config, &stamp)?,
            Outcome::Failed(message) => self.reject_worker_setup(member, (message, false), &stamp)?,
            Outcome::Expired => self.reject_worker_setup(
                member,
                ("The operation was aborted due to timeout".into(), true),
                &stamp,
            )?,
            Outcome::Cancelled => (ResultStep::Cancelled, Vec::new()),
            Outcome::Stale => (ResultStep::Stale, Vec::new()),
        };
        if let ResultStep::Ready {
            driver,
            tool_scope,
            launch,
            ..
        } = &mut step
        {
            *launch = source.map(|source| super::roles::Launch::new(member, source, &drive));
            *driver = super::roles::worker_driver(&drive, tool_scope.as_ref());
        }
        if let Some(attempt) = step.attempt() {
            self.0.setup_finished(member, attempt, &stamp)?;
        }
        if matches!(step, ResultStep::Failed { .. }) {
            self.0.discard_failed_setup(member, &stamp)?;
        }
        Ok((step, ready))
    }

    fn provision_worker(
        &mut self,
        member: MemberId,
        configured: Configured,
        at: &Stamp,
    ) -> Result<(ResultStep, Vec<MemberId>), ManagedFault> {
        let Configured {
            session,
            agent_id,
            inheritance,
        } = configured;
        if agent_id.is_empty() || agent_id.len() > 256 {
            return self.reject_worker_setup(member, ("invalid worker agent identity".into(), false), at);
        }
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        if let Some(guards) = &inheritance
            && let Err(error) = guards.check(&owner.template)
        {
            return self.reject_worker_setup(member, (error.to_string(), false), at);
        }
        let mut config = session.resolve(&owner.template, at.at.clone(), inheritance.is_some());
        let role = owner.member_role(member);
        let worker = worker_id(member)?;
        let commissioned = owner.members.has_dependencies(worker);
        owner.install_scoped_worker_controls(&mut config, (role.as_ref(), commissioned));
        let mut candidate = match JsonSession::from_config(config) {
            Ok(session) => session,
            Err(error) => return self.reject_worker_setup(member, (error.to_string(), false), at),
        };
        let current = self
            .0
            .sessions
            .get_mut(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if current.active.is_some() || owner.closing {
            return Err(WireFault::Run(Fault::CompletionOrder).into());
        }
        if let Err(error) = candidate.log.take_before_start(&mut current.log) {
            return self.reject_worker_setup(member, (error.to_string(), false), at);
        }
        candidate.history = std::mem::take(&mut current.history);
        let tool_scope = owner.restrict_catalog(
            &mut candidate,
            (role.as_ref(), owner.deny_child_spawn, inheritance.is_some()),
        );
        owner.install_worker_identity(&mut candidate, worker, &agent_id)?;
        candidate.observe_team();
        *current = candidate;
        owner.members.set_worker_agent(worker, agent_id.clone())?;
        owner.timeline.set_agent(member, &agent_id);
        owner.timeline.accept_spawn(member, Some(at));
        owner.catalog_disclosed = true;
        let worker = owner.members.worker(worker).ok_or(super::RosterFault::UnknownWorker)?;
        let worker = to_raw_value(worker).map_err(WireFault::Output)?;
        Ok((
            ResultStep::Ready {
                driver: serde_json::Value::Null,
                launch: None,
                settlement: crate::team::host_ports::ready_settlement(),
                agent_id,
                use_lead_tools: inheritance.is_some(),
                worker,
                tool_scope,
            },
            Vec::new(),
        ))
    }

    fn reject_worker_setup(
        &mut self,
        member: MemberId,
        (message, expired): (String, bool),
        at: &Stamp,
    ) -> Result<(ResultStep, Vec<MemberId>), ManagedFault> {
        let pending = self.0.setups.pending_count();
        let owner = self.0.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let (running, limit) = owner.members.observed_capacity();
        owner.timeline.reject_spawn(
            (member, super::super::timeline::SpawnRejection::Setup),
            (running.saturating_sub(pending + 1), pending + 1, limit),
            at,
        );
        let ready = self.0.settle_failed_setup(
            member,
            WorkerTerminal {
                reason: Reason::Error {
                    failure: ModelFailure::local("TEAM_WORKER_SETUP_FAILED", message.clone()),
                },
                error: None,
                text: String::new(),
                completed: false,
                yielded: false,
                timeout_ms: None,
                structured: None,
            },
            at,
        )?;
        Ok((ResultStep::Failed { message, expired }, ready))
    }
}

impl super::TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn setup_worker_view(
        &self,
        member: MemberId,
    ) -> Result<serde_json::Value, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = owner
            .members
            .worker(worker_id(member)?)
            .ok_or(super::RosterFault::UnknownWorker)?;
        Ok(serde_json::to_value(worker).map_err(WireFault::Output)?)
    }
}

impl super::Coordinator {
    fn install_worker_identity(
        &self,
        candidate: &mut JsonSession,
        worker: super::WorkerId,
        agent_id: &str,
    ) -> Result<(), ManagedFault> {
        if let Some(host) = &mut candidate.lifecycle {
            let request = self.members.resolved_request(worker)?;
            host.worker = Some(crate::run_engine::lifecycle_hooks::session::Worker {
                agent_id: agent_id.to_owned(),
                agent_type: request.role.unwrap_or_else(|| "worker".to_owned()),
                task: Some(request.task),
            });
        }
        Ok(())
    }
}

#[test]
fn setup_addresses_are_unique_before_mutation() {
    assert!(unique([MemberId(1), MemberId(2), MemberId(1)].into_iter()).is_err());
    assert!(unique([MemberId(2), MemberId(1)].into_iter()).is_ok());
}
