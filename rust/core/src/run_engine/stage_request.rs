//! A stage overrides exactly these parts of the base request.
use super::ModelStage;

pub(crate) struct Change {
    pub(crate) text: bool,
    pub(crate) disable_tools: bool,
    pub(crate) force: bool,
}

impl ModelStage {
    pub(crate) fn request_change(self, tools: bool) -> Change {
        let force = self == Self::ForcedFinal;
        Change {
            force,
            text: self == Self::Process,
            disable_tools: force || (self == Self::Final && tools),
        }
    }
}
