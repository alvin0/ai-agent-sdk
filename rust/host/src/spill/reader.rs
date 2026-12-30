//! Store effects for the built-in retrieval tool.
use super::SpillStore;
use crate::{
    Error, PreparedTool, Tool, ToolBudget, ToolContext, ToolSchema,
    core::tool_output::spill::read::{self, Read},
};
use serde_json::Value;
use std::sync::Arc;

/// A parallel, budget-exempt reader. Mounting a store adds this tool automatically.
pub struct ReadSpillTool {
    store: Arc<dyn SpillStore>,
    limit: u32,
}

/// Build a standalone reader for an existing store. Pages default to 8,000 characters.
pub fn read_spill_tool(store: impl SpillStore + 'static) -> ReadSpillTool {
    ReadSpillTool::new(Arc::new(store))
}

impl ReadSpillTool {
    pub(crate) fn new(store: Arc<dyn SpillStore>) -> Self {
        Self {
            store,
            limit: read::PAGE_SIZE,
        }
    }

    /// Set the default page length in Unicode code points. Searches still return at most 200 lines.
    pub fn page_size(mut self, characters: u32) -> Self {
        self.limit = characters;
        self
    }
}

impl Tool for ReadSpillTool {
    fn schema(&self) -> ToolSchema {
        read::schema(self.limit)
    }

    fn budget(&self) -> ToolBudget {
        ToolBudget::reader()
    }

    fn prepare(&self, args: Value, _: ToolContext) -> Result<PreparedTool, Error> {
        let request = read::parse(&args, self.limit)?;
        Ok(PreparedTool::new(read::MODE, retrieve(self.store.clone(), request)))
    }
}

async fn retrieve(store: Arc<dyn SpillStore>, request: Read) -> Result<Value, Error> {
    Ok(match request {
        Read::Page { locator, offset, limit } => {
            let page = store.read(&locator, offset, limit).await?;
            read::page(locator, page)
        }
        Read::Search {
            locator,
            pattern,
            limit,
        } => {
            let lines = store.search(&locator, &pattern, limit).await?;
            read::matches(locator, lines)
        }
    })
}
