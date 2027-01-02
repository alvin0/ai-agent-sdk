//! Attach one materialized capability snapshot to a model request.
use super::{
    AgentRun, EffectId, Fault, ModelStage, Phase, Step, ToolSurface,
    model_request_limit::{CatalogWidth, Limit},
    protocol::ToolRegistration,
};
use serde::Deserialize;

impl From<Fault> for super::program::AdmissionFault {
    fn from(error: Fault) -> Self {
        Self::Invalid(error)
    }
}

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
    // A caller's live catalog has advertised names, not execution capabilities.
    pub(super) advertised: Option<bool>,
    pub(super) tools: Vec<ToolRegistration>,
    pub(super) program_facts: Option<std::sync::Arc<[super::program::ToolFacts]>>,
    pub(super) request_limit: Option<Limit>,
    pub(super) program_request_width: Option<CatalogWidth>,
}

/// Requests may already capture every time. A registry edit additionally
/// invalidates dispatch for the next unprepared call within the current batch.
#[derive(Default)]
pub(super) struct Refresh {
    pub(super) request: bool,
    pub(super) dispatch: bool,
    pub(super) advertised: Option<bool>,
}

impl Refresh {
    pub(super) fn changed(&mut self) {
        self.request = true;
        self.dispatch = true;
    }
}

impl AgentRun {
    pub(super) fn refresh_dispatch(&mut self, id: EffectId, mut snapshot: Snapshot) -> Result<(), Fault> {
        let current = self
            .request_tools(id, &mut snapshot, None)
            .map_err(|error| match error {
                super::program::AdmissionFault::Invalid(fault) => fault,
                super::program::AdmissionFault::Hidden(_) => Fault::InvalidConfig,
            })?;
        self.tool_catalog = current.dispatch;
        self.refresh.dispatch = false;
        Ok(())
    }

    fn request_tools(
        &mut self,
        id: EffectId,
        snapshot: &mut Snapshot,
        request: Option<ModelStage>,
    ) -> Result<super::program::Visible, super::program::AdmissionFault> {
        if snapshot.paired {
            return Err(Fault::CompletionKind.into());
        }
        match (snapshot.request_limit.as_ref(), self.request_limit.as_ref()) {
            (None, None) => {}
            (Some(received), Some(previous)) if received.valid() && received.same_limit(previous) => {}
            _ => return Err(Fault::InvalidConfig.into()),
        }
        let mode = (self.config.mode, self.config.user_input.is_some());
        let program_facts = match (snapshot.catalog_ref.take(), snapshot.program_facts.take()) {
            (None, facts) => facts,
            (Some(reference), None) => Some(
                self.programs
                    .as_ref()
                    .ok_or(Fault::CompletionKind)?
                    .resolve(reference)?,
            ),
            (Some(_), Some(_)) => return Err(Fault::CompletionKind.into()),
        };
        let tools = std::mem::take(&mut snapshot.tools);
        match (&mut self.programs, program_facts) {
            (None, None) => Ok(super::program::Visible {
                dispatch: Self::catalog(tools, mode)?,
                slots: Vec::new(),
            }),
            (Some(programs), Some(facts)) => programs.catalog((id, tools, facts), request, mode),
            _ => Err(Fault::CompletionKind.into()),
        }
    }

    pub(super) fn apply_model_catalog(
        &mut self,
        step: &mut Step,
        id: EffectId,
        snapshot: Snapshot,
    ) -> Result<(), Fault> {
        let Phase::CaptureCatalog(messages) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        self.refresh.dispatch = false;
        self.refresh.advertised = snapshot.advertised;
        let mut snapshot = snapshot;
        let catalog = match self.request_tools(id, &mut snapshot, Some(self.model_stage)) {
            Ok(tools) => tools,
            Err(super::program::AdmissionFault::Invalid(fault)) => return Err(fault),
            Err(super::program::AdmissionFault::Hidden(reason)) => {
                let failure = super::ModelFailure::local("PROGRAM_HIDDEN_CHOICE", reason.to_string());
                self.finish(step, super::Reason::Error { failure });
                return Ok(());
            }
        };
        if self.programs.is_some() {
            step.model_tool_slots = Some(catalog.slots);
        }
        let catalog = catalog.dispatch;
        if self.steps == 1 && self.config.structured_output && self.model_stage != ModelStage::ForcedFinal {
            let offered = snapshot.advertised.unwrap_or_else(|| !catalog.is_empty());
            let callable = match self.tool_surface {
                ToolSurface::Disabled { .. } => false,
                ToolSurface::Direct => offered,
                ToolSurface::Catalog { native } => native || offered,
            };
            self.start_stage(callable);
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

impl AgentRun {
    // A model response can arrive without any tool call. Only the scheduler
    // needs implementations, their budgets and approval modes.
    pub(super) fn load_batch(&mut self, step: &mut Step, calls: Vec<super::ToolCall>) -> Result<(), Fault> {
        let dispatch = Some(calls.iter().map(|call| call.tool_name.clone()).collect());
        self.phase = Phase::Tools(calls);
        step.effects.push(super::Effect::CaptureModelCatalog {
            id: self.next_id()?,
            context_only: false,
            pair_if_empty: false,
            disable_choice: false,
            dispatch,
        });
        Ok(())
    }

    pub(super) fn batch_loaded(&mut self, step: &mut Step, replies: Vec<super::Completion>) -> Result<(), Fault> {
        let Some(super::Completion::ModelCatalogCaptured { id, snapshot }) = replies.into_iter().next() else {
            return Err(Fault::CompletionKind);
        };
        let Phase::Tools(calls) = std::mem::replace(&mut self.phase, Phase::Ready) else {
            return Err(Fault::CompletionKind);
        };
        self.refresh_dispatch(id, snapshot)?;
        self.schedule_tools(step, calls)
    }
}
