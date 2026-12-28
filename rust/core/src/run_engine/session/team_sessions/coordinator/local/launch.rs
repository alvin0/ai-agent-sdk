//! What the host does for a new worker before the worker joins the team.
use crate::run_engine::host_executor::WireAction;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Launch {
    #[serde(skip_serializing_if = "Option::is_none")]
    hold: Option<WireAction<&'static str, (bool,)>>,
    setup: bool,
}

impl Launch {
    pub(super) fn new(hold: bool, setup: bool) -> Self {
        Self {
            // The host owns the pending promise. A failed registration has to
            // release it before closing, even if the callback detached it.
            hold: hold.then(|| WireAction::call("close", (true,))),
            setup,
        }
    }
}
