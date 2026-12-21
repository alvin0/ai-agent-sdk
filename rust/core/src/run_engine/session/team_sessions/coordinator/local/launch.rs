//! A delivery reservation is not an admitted worker until the custom sender completes.
use crate::run_engine::host_executor::WireAction;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Launch {
    registration: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    hold: Option<WireAction<&'static str, (bool,)>>,
    setup: bool,
}

impl Launch {
    pub(super) fn new(intercept: bool, hold: bool, setup: bool) -> Self {
        Self {
            registration: if intercept { "afterDelivery" } else { "immediate" },
            // The host owns the pending promise. A failed registration has to
            // release it before closing, even if the callback detached it.
            hold: hold.then(|| WireAction::call("close", (true,))),
            setup,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Launch;
    #[test]
    fn intercepted_delivery_defers_registration() {
        let launch = Launch::new(true, true, true);
        assert_eq!(launch.registration, "afterDelivery");
        assert!(launch.hold.is_some() && launch.setup);
        assert_eq!(Launch::new(false, false, false).registration, "immediate");
    }
}
