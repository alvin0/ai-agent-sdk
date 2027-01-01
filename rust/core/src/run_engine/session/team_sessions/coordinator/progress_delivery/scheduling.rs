//! Resolve target identities and validate a new schedule against the retained team.
use super::{Coordinator, Facts, ManagedFault, RunFault, Stamp, Stop, Targets, WireFault, fault_message};
use crate::run_engine::{ToolOutcome, session::team_sessions::progress::request::Request};
use serde_json::{Value, json};
use std::collections::BTreeSet;

impl Coordinator {
    fn progress_targets(&self, names: Option<Vec<&str>>) -> Result<Targets, ManagedFault> {
        let Some(names) = names else {
            return Ok(Targets::Everyone);
        };
        let mut unique = BTreeSet::new();
        let ids = names
            .into_iter()
            .filter(|name| unique.insert(*name))
            .map(|name| {
                self.worker_address(name)
                    .map(|(_, member)| member)
                    .ok_or(ManagedFault::Argument {
                        code: "TEAM_INVALID_PROGRESS_TARGET",
                        message: "targets must name current managed workers".into(),
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Targets::Selected(ids))
    }

    pub(super) fn progress_facts(&self, stamp: &Stamp, targets: &Targets) -> Facts {
        let busy = match targets {
            Targets::Everyone => self.members.has_unsettled(),
            Targets::Selected(ids) => ids.iter().any(|&id| self.pending(id)),
        };
        Facts {
            now: stamp.monotonic_ms,
            closed: self.closing,
            cancelled: false,
            lead_alive: self.progress_driver.state.invocation_active(),
            busy,
        }
    }

    fn replace_progress(&mut self, stamp: &Stamp) {
        let effect = self.progress_driver.state.stop(Stop::Replaced);
        self.progress_driver.publish(stamp, effect);
    }

    pub(in crate::run_engine::session::team_sessions) fn configure_progress(
        &mut self,
        input: &Value,
        stamp: &Stamp,
    ) -> Result<ToolOutcome, ManagedFault> {
        use crate::run_engine::session::team_sessions::controls;
        let request = match Request::parse(input) {
            Ok(request) => request,
            Err(error) => {
                self.replace_progress(stamp);
                return Ok(controls::invalid(error.message()));
            }
        };
        match request {
            Request::Stop => {
                let effect = self.progress_driver.state.stop(Stop::Requested);
                self.progress_driver.publish(stamp, effect);
                controls::indented(json!({"scheduled":false}))
            }
            Request::Schedule {
                interval_ms,
                worker_names,
            } => {
                let targets = match self.progress_targets(worker_names) {
                    Ok(targets) => targets,
                    Err(ManagedFault::Argument { message, .. }) => {
                        self.replace_progress(stamp);
                        return Ok(controls::failure("TOOL_FAILED", message));
                    }
                    Err(error) => return Err(error),
                };
                let facts = self.progress_facts(stamp, &targets);
                let actions = match self
                    .progress_driver
                    .state
                    .configure(interval_ms, targets, (facts, &stamp.at))
                {
                    Ok(actions) => actions,
                    Err(error) => return Ok(controls::failure("TOOL_FAILED", fault_message(error))),
                };
                if !actions.is_empty() {
                    self.progress_driver.activity.delivered();
                }
                self.progress_driver
                    .output
                    .extend(actions.into_iter().map(|effect| (stamp.clone(), effect)));
                let view = self
                    .progress_driver
                    .state
                    .view()
                    .ok_or(WireFault::Run(RunFault::CompletionOrder))?;
                controls::indented(json!({
                    "scheduled": view.reason.is_none(),
                    "interval_ms": super::super::super::wait_tools::js_number(view.frame.interval_ms),
                    "targets": self.timeline.progress_targets(&view.frame.targets),
                }))
            }
        }
    }
}

impl Coordinator {
    pub(super) fn parse_public_progress(&mut self, input: &Value, stamp: &Stamp) -> Result<String, ManagedFault> {
        let error = Request::parse(input).err();
        if error.is_some() {
            self.replace_progress(stamp);
        }
        Ok(super::encode(&json!({
            "error": error.map(|error| json!({"name":"TypeError","message":error.message()})),
            "actions": self.take_progress()?
        }))?)
    }

    pub(super) fn configure_public_progress(&mut self, input: &Value, stamp: &Stamp) -> Result<String, ManagedFault> {
        if self.lead_join.active() {
            self.progress_started(super::MemberId::LEAD, stamp);
        }
        let outcome = self.configure_progress(input, stamp)?;
        Ok(super::encode(&json!({
            "actions":self.take_progress()?,
            "error":outcome.error.map(|error| json!({"name":"Error","message":error.message})),
            "value":outcome.value,
        }))?)
    }
}
