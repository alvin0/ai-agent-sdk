//! Batch optional user-provided program descriptions before the step hooks.
use super::catalog::Descriptor;
use serde::Serialize;

/// Pre-rendered text for one immutable SDK catalog. No guest is invoked to render a section.
pub(in crate::run_engine) struct Section {
    pub(in crate::run_engine) name: String,
    pub(in crate::run_engine) text: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub(in crate::run_engine) enum Input {
    Absent,
    TooLarge { size: usize },
    Render { tools: Vec<Descriptor> },
}

#[derive(Clone, Debug, Serialize)]
pub struct Request {
    pub(in crate::run_engine) name: String,
    #[serde(flatten)]
    pub(super) source: Input,
}

impl Request {
    pub(in crate::run_engine) fn absent(&self) -> bool {
        matches!(self.source, Input::Absent)
    }
}

pub(in crate::run_engine) fn section_name(tool: &str) -> String {
    crate::tool::grant::section_id(tool.chars().map(u32::from))
}
