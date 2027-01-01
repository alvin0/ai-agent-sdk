//! A single exclusive parent activation shares a run-scoped result store.
use super::{
    activation::Programs,
    catalog::{AdmissionFault, Catalog, Config, Descriptor, Scope, Visible},
    child,
    retained::Limits,
    work::{Approval, Ending, Parent, Summary, Work},
};
use crate::run_engine::model_catalog::CatalogRef;
use crate::run_engine::{
    EffectId, Fault, ModelStage, SlotId, deep::Mode, thrown::Thrown, tool_deadline::PipelineDeadline, wire::WireFault,
};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Attachment {
    Open { id: EffectId, descriptors: Vec<Descriptor> },
    Rejected { code: &'static str, message: String },
}

pub(in crate::run_engine) struct Runtime {
    catalog: Catalog,
    pub(in crate::run_engine) standalone: bool,
    pub(in crate::run_engine) sections: Option<std::sync::Arc<[super::context::Section]>>,
    pub(in crate::run_engine) programs: Programs,
    parent: Option<(SlotId, EffectId)>,
}

impl Runtime {
    pub(in crate::run_engine) fn new(mut config: Config, identity_seed: String) -> Result<Self, Fault> {
        Ok(Self {
            sections: config.sections.take(),
            catalog: Catalog::new(config)?,
            standalone: false,
            programs: Programs::new(retention_limits()?, identity_seed),
            parent: None,
        })
    }

    pub(in crate::run_engine) fn restrict(&self, tools: &mut crate::run_engine::ToolCatalog) {
        self.catalog.filter_fixed(tools)
    }

    pub(in crate::run_engine) fn resolve(
        &self,
        reference: CatalogRef,
    ) -> Result<std::sync::Arc<[super::exposure::ToolFacts]>, Fault> {
        self.catalog.resolve(reference)
    }

    pub(in crate::run_engine) fn catalog(
        &mut self,
        snapshot: (
            EffectId,
            Vec<crate::run_engine::protocol::ToolRegistration>,
            std::sync::Arc<[super::exposure::ToolFacts]>,
        ),
        stage: Option<ModelStage>,
        session: (Mode, bool),
    ) -> Result<Visible, AdmissionFault> {
        self.catalog.admit(snapshot, stage, session)
    }

    pub(in crate::run_engine) fn context_names(&self) -> &[String] {
        self.catalog.context_names()
    }

    pub(in crate::run_engine) fn contexts(&self, tools: &[super::exposure::ToolFacts]) -> Vec<super::context::Request> {
        self.catalog.contexts(tools)
    }

    pub(in crate::run_engine) fn registered(&self, name: &str) -> bool {
        self.catalog.registered(name)
    }

    pub(in crate::run_engine) fn activate(
        &mut self,
        (id, slot): (EffectId, SlotId),
        (name, call): (&str, String),
        config: ActivationLimits<'_>,
    ) -> Result<Option<Attachment>, Fault> {
        if !self.registered(name) {
            return Ok(None);
        }
        let child_config = child::Config {
            lifecycle: config.lifecycle,
            callbacks: config.callbacks.to_vec(),
            broker: config.broker,
            checkpoint: config.checkpoint,
            legacy_errors: config.legacy_errors,
            awaits_person: false,
            timeout: None,
            asks: config.asks,
        };
        let Some(selected) = self.catalog.program((name, &child_config), config.pipeline) else {
            return Ok(None);
        };
        let Scope {
            owner,
            descriptors,
            maximum,
            children,
        } = match selected {
            Ok(scope) => scope,
            Err(size) => {
                return Ok(Some(Attachment::Rejected {
                    code: "PROGRAM_GRANT_TOO_LARGE",
                    message: crate::tool::grant::access::too_large(size).ok_or(Fault::InvalidConfig)?,
                }));
            }
        };
        let work = Work::new(
            maximum,
            children,
            config.remaining,
            Parent {
                id,
                tool: owner,
                slot,
                call,
                max_result_bytes: config.max_result_bytes,
                place: config.place,
                calls: config.calls,
            },
        )?;
        self.programs.activate(id, owner, work)?;
        self.parent = Some((slot, id));
        Ok(Some(Attachment::Open { id, descriptors }))
    }

    pub(in crate::run_engine) fn begin_child(&mut self, id: EffectId, packet: &str) -> Result<String, WireFault> {
        self.programs.call(id, packet)
    }

    pub(in crate::run_engine) fn resume_child(&mut self, id: EffectId, packet: &str) -> Result<String, WireFault> {
        self.programs.resume(id, packet)
    }

    pub(in crate::run_engine) fn load(&mut self, id: EffectId, packet: &str) -> Result<String, WireFault> {
        self.programs.load(id, packet)
    }

    pub(in crate::run_engine) fn release(&mut self, id: EffectId, handle: &str) -> Result<bool, WireFault> {
        self.programs.release(id, handle)
    }

    pub(in crate::run_engine) fn finish(&mut self, slot: SlotId) -> Result<Option<Summary>, Fault> {
        let Some((active, id)) = self.parent else {
            return Ok(None);
        };
        if slot != active {
            return Ok(None);
        }
        let result = self.programs.finish(id)?;
        self.parent = None;
        Ok(Some(result))
    }

    pub(in crate::run_engine) fn ending(&self, id: EffectId) -> Ending {
        self.programs.ending(id)
    }

    pub(in crate::run_engine) fn active_trace(&self, id: EffectId) -> Option<(&str, &str, &str)> {
        self.programs.active_trace(id)
    }

    pub(in crate::run_engine) fn take_approval(&mut self, id: EffectId) -> Approval {
        self.programs.take_approval(id)
    }

    pub(in crate::run_engine) fn fatal(&self) -> Option<&Thrown> {
        self.programs.fatal()
    }

    pub(in crate::run_engine) fn close(&mut self) -> Option<Summary> {
        self.parent = None;
        self.programs.close()
    }
}

pub(in crate::run_engine) struct ActivationLimits<'a> {
    pub(in crate::run_engine) lifecycle: Option<std::sync::Arc<crate::run_engine::lifecycle_hooks::dispatch::Registry>>,
    pub(in crate::run_engine) callbacks: &'a [crate::run_engine::tool_policy::Callback],
    pub(in crate::run_engine) broker: bool,
    pub(in crate::run_engine) checkpoint: bool,
    pub(in crate::run_engine) legacy_errors: bool,
    pub(in crate::run_engine) place: (u32, u32),
    pub(in crate::run_engine) pipeline: Option<PipelineDeadline>,
    pub(in crate::run_engine) remaining: Option<u32>,
    pub(in crate::run_engine) max_result_bytes: Option<u64>,
    pub(in crate::run_engine) calls: crate::run_engine::report::ToolCap,
    pub(in crate::run_engine) asks: Option<child::Asks>,
}

pub(super) fn retention_limits() -> Result<Limits, Fault> {
    let sizes = crate::agent_loop::program_constants::DEFAULT_PROGRAM_RESULT_LIMITS;
    let get = |key| {
        sizes
            .iter()
            .find_map(|(name, size)| (*name == key).then_some(*size))
            .ok_or(Fault::InvalidConfig)
    };
    let usize_size = |key| usize::try_from(get(key)?).map_err(|_| Fault::InvalidConfig);
    Ok(Limits {
        ttl_ms: u64::from(get("ttlMs")?),
        max_entries: usize_size("maxEntries")?,
        max_entry_bytes: usize_size("maxEntryBytes")?,
        max_total_bytes: usize_size("maxTotalBytes")?,
    })
}
