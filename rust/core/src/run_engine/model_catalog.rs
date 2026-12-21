//! Attach one materialized capability snapshot to a model request.
use super::{
    AgentRun, EffectId, Fault, ModelStage, Phase, Step, ToolSurface,
    model_request_limit::{CatalogWidth, Limit},
    protocol::ToolRegistration,
};
use serde::Deserialize;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct CatalogRef {
    pub version: EffectId,
    pub generations: Vec<u32>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    pub(super) catalog_ref: Option<CatalogRef>,
    #[serde(default)]
    pub(super) paired: bool,
    tools: Vec<ToolRegistration>,
    pub(super) program_facts: Option<std::sync::Arc<[super::program::ToolFacts]>>,
    request_limit: Option<Limit>,
    program_request_width: Option<CatalogWidth>,
}

impl AgentRun {
    pub(super) fn apply_model_catalog(
        &mut self,
        step: &mut Step,
        id: EffectId,
        snapshot: Snapshot,
    ) -> Result<(), Fault> {
        let Phase::CaptureCatalog(messages) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        if snapshot.paired {
            return Err(Fault::CompletionKind);
        }
        match (snapshot.request_limit.as_ref(), self.request_limit.as_ref()) {
            (None, None) => {}
            (Some(received), Some(previous)) if received.valid() && received.same_limit(previous) => {}
            _ => return Err(Fault::InvalidConfig),
        }
        let mode = (self.config.mode, self.config.user_input.is_some());
        let program_facts = match (snapshot.catalog_ref, snapshot.program_facts) {
            (None, facts) => facts,
            (Some(reference), None) => Some(
                self.programs
                    .as_ref()
                    .ok_or(Fault::CompletionKind)?
                    .resolve(reference)?,
            ),
            (Some(_), Some(_)) => return Err(Fault::CompletionKind),
        };
        let catalog = match (&mut self.programs, program_facts) {
            (None, None) => Self::catalog(snapshot.tools, mode)?,
            (Some(programs), Some(facts)) => {
                match programs.catalog((id, snapshot.tools, facts), self.model_stage, mode) {
                    Ok(visible) => {
                        step.model_tool_slots = Some(visible.slots);
                        visible.dispatch
                    }
                    Err(super::program::AdmissionFault::Invalid(fault)) => return Err(fault),
                    Err(super::program::AdmissionFault::Hidden(reason)) => {
                        let failure = super::ModelFailure::local("PROGRAM_HIDDEN_CHOICE", reason.to_string());
                        self.finish(step, super::Reason::Error { failure });
                        return Ok(());
                    }
                }
            }
            _ => return Err(Fault::CompletionKind),
        };
        if self.steps == 1 && self.config.structured_output && self.model_stage != ModelStage::ForcedFinal {
            let callable = match self.tool_surface {
                ToolSurface::Disabled => false,
                ToolSurface::Direct => !catalog.is_empty(),
                ToolSurface::Catalog { native } => native || !catalog.is_empty(),
            };
            self.model_stage = ModelStage::new(true, callable);
        }
        self.tool_catalog = catalog;
        self.request_limit = match (snapshot.request_limit, snapshot.program_request_width) {
            (Some(empty), Some(width)) => {
                Some(width.selected(empty, step.model_tool_slots.as_deref().ok_or(Fault::CompletionKind)?)?)
            }
            (limit, None) => limit,
            (None, Some(_)) => return Err(Fault::InvalidConfig),
        };
        self.dispatch_captured_model(step, messages)
    }
}
