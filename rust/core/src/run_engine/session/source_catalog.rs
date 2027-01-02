//! Validate a runtime callback catalog before admitting its input or starting the adapter.
use super::Active;
use crate::run_engine::{
    AgentRun, FailureDiagnostic, Fault, ToolCatalog, observation::record::Ended, protocol::ToolRegistration,
    report::Status, wire::WireFault,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    pub(super) tools: Vec<ToolRegistration>,
    pub(super) references: Vec<Reference>,
    pub(super) request_limit: Option<crate::run_engine::model_request_limit::Limit>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
/// Source revision pinned while this run was active.
pub struct Reference {
    /// Identifier of the registered source.
    pub source_id: String,
    /// Revision in effect when the turn began.
    pub revision: String,
}

impl Snapshot {
    pub(super) fn admit(self, shared: &ToolCatalog) -> Result<(ToolCatalog, Vec<Reference>), WireFault> {
        let mut ids = HashSet::with_capacity(self.references.len());
        for reference in &self.references {
            if !crate::composition::string_is_bounded(&reference.source_id, 256)
                || !crate::composition::string_is_bounded(&reference.revision, 256)
                || !ids.insert(reference.source_id.as_str())
            {
                return Err(WireFault::Run(Fault::InvalidConfig));
            }
        }
        let catalog = AgentRun::extend_catalog(shared, self.tools).map_err(WireFault::Run)?;
        Ok((catalog, self.references))
    }
}

use super::{JsonSession, Stamp};
use crate::{
    model::Message,
    run_engine::{Completion, EffectId, Step, thrown::Thrown},
};

pub(super) struct Pending {
    id: EffectId,
    message: Option<std::sync::Arc<Message>>,
    tools_disabled: bool,
}

impl Pending {
    fn new(id: EffectId, message: Option<std::sync::Arc<Message>>, tools_disabled: bool) -> Self {
        Self {
            id,
            message,
            tools_disabled,
        }
    }
}

impl JsonSession {
    pub(super) fn start_with_sources(
        &mut self,
        (run, message): (&mut AgentRun, Option<std::sync::Arc<Message>>),
        (capture, tools_disabled): (bool, bool),
        stamp: &Stamp,
    ) -> Result<(Step, Option<Box<Pending>>), WireFault> {
        if capture {
            let id = run.next_id().map_err(WireFault::Run)?;
            run.history = std::mem::take(&mut self.history);
            let step = Step {
                effects: vec![crate::run_engine::Effect::PrepareToolSources { id }],
                ..Step::default()
            };
            // The team command batch validates every receipt before changing
            // any member. Publish this admission effect to the same typed
            // pending list as ordinary run effects.
            return Ok((
                run.publish(step),
                Some(Box::new(Pending::new(id, message, tools_disabled))),
            ));
        }
        let step = self.admit(run, message, stamp).inspect_err(|_| {
            self.maintenance = run.maintenance.take();
        })?;
        Ok((step, None))
    }

    pub(super) fn resume_tool_sources(&mut self, reply: Completion, stamp: &Stamp) -> Result<Step, WireFault> {
        let active = self.active.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        let pending = active
            .pending_tool_sources
            .as_ref()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        if pending.id != reply.id() {
            return Err(WireFault::Run(Fault::CompletionOrder));
        }
        match reply {
            Completion::ToolSourcesPrepared { snapshot, .. } => {
                if match (&snapshot.request_limit, &active.run.request_limit) {
                    (None, None) => false,
                    (Some(received), Some(current)) => !received.same_limit(current),
                    _ => true,
                } {
                    return Err(WireFault::Run(Fault::CompletionKind));
                }
                let request_limit = snapshot.request_limit;
                let snapshot = Snapshot {
                    request_limit: None,
                    ..snapshot
                };
                if request_limit.as_ref().is_some_and(|limit| !limit.valid()) {
                    return Err(WireFault::Run(Fault::InvalidConfig));
                }
                let (catalog, references) = snapshot.admit(&active.run.tool_catalog)?;
                let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
                active.run.request_limit = request_limit;
                self.admit_source_catalog(catalog, references, stamp)
            }
            Completion::Failure {
                error,
                diagnostic,
                call_id: None,
                aborted,
                skills,
                ..
            } => {
                let active = self.active.as_mut().ok_or(WireFault::Run(Fault::Finished))?;
                active.pending_tool_sources.take();
                if skills {
                    active.fail_skills(aborted, diagnostic.as_ref());
                }
                let mut step = Step::default();
                let failure = Thrown::retained(error, diagnostic).ends_run(None);
                active.run.fail_host(&mut step, failure);
                if skills {
                    return active.run.publish_with_notices(step).map_err(WireFault::Run);
                }
                Ok(step)
            }
            _ => Err(WireFault::Run(Fault::CompletionKind)),
        }
    }

    fn admit_source_catalog(
        &mut self,
        catalog: ToolCatalog,
        references: Vec<Reference>,
        stamp: &Stamp,
    ) -> Result<Step, WireFault> {
        let mut active = self.active.take().ok_or(WireFault::Run(Fault::Finished))?;
        let pending = active
            .pending_tool_sources
            .take()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?;
        let received_tools = catalog.len() > active.run.tool_catalog.len();
        if active.run.config.structured_output && received_tools && !pending.tools_disabled {
            active.run.start_stage(true);
        }
        self.history = std::mem::take(&mut active.run.history);
        active.run.tool_catalog = catalog;
        active.tool_source_snapshots = references;
        active.publish_source_snapshots = true;
        let step = self.admit(&mut active.run, pending.message, stamp);
        if step.is_err() {
            self.maintenance = active.run.maintenance.take();
        } else {
            active.committed_messages = active.run.history.len();
            self.active = Some(active);
        }
        step
    }
}

impl Active {
    /// The list of the skills did not come. The run ends without a turn.
    fn fail_skills(&mut self, aborted: bool, diagnostic: Option<&FailureDiagnostic>) {
        let status = if aborted { Status::Aborted } else { Status::Error };
        self.run.opened.skills = Some(status);
        if let Some(observation) = &mut self.observation {
            observation.fail_skills(Ended {
                status,
                ..Ended::thrown(diagnostic)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AgentRun, Snapshot, ToolRegistration};
    use crate::run_engine::deep::Mode;
    use std::sync::Arc;

    #[test]
    fn source_callback_ids_are_dense_after_static_callbacks_and_before_local_controls()
    -> Result<(), Box<dyn std::error::Error>> {
        let common = AgentRun::catalog(vec![ToolRegistration::Name("known".into())], (Mode::Deep, true))?;
        let snapshot: Snapshot =
            serde_json::from_str(r#"{"tools":["external"],"references":[{"sourceId":"source","revision":"1"}]}"#)?;
        let (run, references) = snapshot.admit(&common)?;
        assert_eq!(
            run.get("known").map(|tool| tool.id),
            common.get("known").map(|tool| tool.id)
        );
        assert_eq!(references.first().map(|row| row.revision.as_str()), Some("1"));
        assert_eq!(run.get("external").map(|tool| tool.id.0), Some(1));
        assert!(!common.contains_key("external"));
        assert!(Arc::ptr_eq(&common, &Snapshot::default().admit(&common)?.0));
        for (name, control) in common.iter().filter(|(_, registration)| registration.local) {
            assert_eq!(run.get(name).map(|row| row.id.0), Some(control.id.0 + 1));
        }
        Ok(())
    }

    #[test]
    fn a_collision_cannot_replace_the_static_registration() -> Result<(), Box<dyn std::error::Error>> {
        let common = AgentRun::catalog(vec![ToolRegistration::Name("known".into())], (Mode::Basic, false))?;
        let snapshot = Snapshot {
            tools: vec![ToolRegistration::Name("known".into())],
            references: vec![],
            request_limit: None,
        };
        assert!(snapshot.admit(&common).is_err());
        assert_eq!(common.len(), 1);
        Ok(())
    }
}
