//! Route retained tool text to the store owned by this session.
use super::{Resources, SessionBuilder, work::Pending};
use crate::{
    Error,
    core::run_engine::{Completion, Effect},
    spill::{ReadSpillTool, SpillStore},
};
use std::sync::Arc;

impl SessionBuilder {
    /// Save oversized tool output and add read_tool_output to the catalog.
    /// Without a store the result is truncated, as it is on a failed save.
    pub fn spill_store(mut self, store: impl SpillStore + 'static) -> Self {
        self.spill = Some(Arc::new(store));
        self
    }
}

pub(super) fn attach(
    store: &Option<Arc<dyn SpillStore>>,
    definition: &mut super::Definition,
    tools: &mut Arc<super::Tools>,
) -> Result<(), Error> {
    if let Some(store) = store {
        definition.install_reader()?;
        let reader = ReadSpillTool::new(store.clone());
        Arc::make_mut(tools).insert(crate::spill::SPILL_TOOL_NAME.into(), Arc::new(reader));
    }
    Ok(())
}

impl Resources {
    pub(super) fn save_spill(&self, effect: Effect) -> Result<Pending, Error> {
        let (id, text, context) = effect.spill_call()?;
        let store = self.spill.clone().ok_or_else(|| Error::host("missing spill store"))?;
        Ok(Pending::Callback(Box::pin(async move {
            Completion::spilled(id, store.save(text, context).await)
        })))
    }
}
