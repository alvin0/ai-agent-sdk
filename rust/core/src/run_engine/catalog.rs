//! The immutable, indexed tool catalog shared by a session's turns.
use super::{AgentRun, Fault, ToolId, protocol::ToolRegistration};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy)]
pub(super) struct Registration {
    pub(super) id: ToolId,
    pub(super) classify: bool,
    /// A name-only registration uses the original alternating prepare/start protocol.
    pub(super) callback: bool,
    pub(super) awaits_person: bool,
    pub(super) timeout: Option<super::tool_deadline::BodyDeadline>,
    pub(super) max_output_tokens: Option<super::tool_result::TokenLimit>,
    pub(super) budget_exempt: bool,
    pub(super) completion_exempt: bool,
    pub(super) local: bool,
    pub(super) control: Option<crate::team::managed_catalog::Tool>,
}

pub(super) type ToolCatalog = Arc<HashMap<String, Registration>>;

pub(super) enum ToolSurface {
    Direct,
    Catalog {
        native: bool,
    },
    /// The model is asked not to call a tool. A call that it still makes runs.
    Disabled {
        native: bool,
    },
}

impl AgentRun {
    pub fn new(mut config: super::Config) -> Result<Self, Fault> {
        let mode = (config.mode, config.user_input.is_some());
        let catalog = Self::catalog(std::mem::take(&mut config.tools), mode)?;
        Self::with_catalog(config, catalog)
    }

    pub(super) fn catalog(
        registrations: Vec<ToolRegistration>,
        (mode, user_input): (super::deep::Mode, bool),
    ) -> Result<ToolCatalog, Fault> {
        let mut tool_catalog = HashMap::with_capacity(registrations.len());
        Self::register_tools(&mut tool_catalog, 0, registrations)?;
        // Clarification can be explicitly granted to a nested program. Its
        // capability follows the caller's tools, before top-level controls.
        if user_input {
            let name = super::deep::clarification::ASK;
            Self::control(&mut tool_catalog, name, false)?.awaits_person = true;
        }
        if mode != super::deep::Mode::Basic {
            Self::control(&mut tool_catalog, super::deep::SUBMIT, true)?;
        }
        Ok(Arc::new(tool_catalog))
    }

    fn control<'a>(
        catalog: &'a mut HashMap<String, Registration>,
        name: &str,
        completion_exempt: bool,
    ) -> Result<&'a mut Registration, Fault> {
        let id = ToolId(u32::try_from(catalog.len()).map_err(|_| Fault::InvalidConfig)?);
        let std::collections::hash_map::Entry::Vacant(place) = catalog.entry(name.to_owned()) else {
            return Err(Fault::InvalidConfig);
        };
        Ok(place.insert(Registration {
            id,
            classify: false,
            callback: false,
            awaits_person: false,
            timeout: None,
            max_output_tokens: None,
            budget_exempt: true,
            completion_exempt,
            local: true,
            control: None,
        }))
    }

    pub(super) fn extend_catalog(
        shared: &ToolCatalog,
        registrations: Vec<ToolRegistration>,
    ) -> Result<ToolCatalog, Fault> {
        if registrations.is_empty() {
            return Ok(Arc::clone(shared));
        }
        let mut catalog = shared.as_ref().clone();
        let local_shift = u32::try_from(registrations.len()).map_err(|_| Fault::InvalidConfig)?;
        let mut callback_count = catalog.len();
        for local in catalog.values_mut().filter(|registration| registration.local) {
            local.id.0 = local.id.0.checked_add(local_shift).ok_or(Fault::InvalidConfig)?;
            callback_count -= 1;
        }
        Self::register_tools(&mut catalog, callback_count, registrations)?;
        Ok(Arc::new(catalog))
    }

    fn register_tools(
        tool_catalog: &mut HashMap<String, Registration>,
        first_id: usize,
        registrations: Vec<ToolRegistration>,
    ) -> Result<(), Fault> {
        for (index, registration) in (first_id..).zip(registrations) {
            let callback = matches!(registration, ToolRegistration::Callback(_));
            let descriptor = registration.descriptor();
            let id = ToolId(u32::try_from(index).map_err(|_| Fault::InvalidConfig)?);
            if descriptor.name.is_empty()
                || tool_catalog
                    .insert(
                        descriptor.name,
                        Registration {
                            id,
                            classify: descriptor.classify,
                            callback,
                            awaits_person: descriptor.awaits_person,
                            timeout: descriptor.timeout,
                            max_output_tokens: descriptor.max_output_tokens,
                            budget_exempt: descriptor.budget_exempt,
                            completion_exempt: descriptor.completion_exempt,
                            local: false,
                            control: descriptor.control,
                        },
                    )
                    .is_some()
            {
                return Err(Fault::InvalidConfig);
            }
        }
        Ok(())
    }
}
