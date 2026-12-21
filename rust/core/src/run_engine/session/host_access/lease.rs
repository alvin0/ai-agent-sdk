//! Resolve lease requests carrying the current session status.
use super::leases;
use crate::run_engine::host_executor::{HostAction, HostOperation, WireAction};
use serde_json::{Value, json};
pub(super) enum Status {
    Release([bool; 5]),
    Idle([bool; 3]),
}
struct Lease;
type Action = WireAction<&'static str, [(); 0]>;
impl HostOperation for Lease {
    type Receipt = Status;
    type Effect = Action;
    type Output = Action;
    type Error = Action;
    fn resume(&mut self, status: Status) -> HostAction<Action, Action, Action> {
        match status {
            Status::Release(facts) => match leases::release_plan(facts) {
                "busy" => HostAction::Throw(Action::Throw { key: "busy" }),
                key => HostAction::Effect(Action::call(key, [])),
            },
            Status::Idle(facts) => HostAction::Effect(Action::call(leases::idle(facts), [])),
        }
    }
}
pub(super) fn resolve(status: Status) -> Value {
    match Lease.resume(status) {
        HostAction::Effect(action) | HostAction::Finish(action) | HostAction::Throw(action) => json!(action),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn close_selects_the_live_handle_without_losing_precedence() {
        for (index, key) in [
            "finish",
            "cancelAndClose",
            "join",
            "join",
            "released",
            "released",
            "released",
            "released",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(
                resolve(Status::Release([
                    false,
                    false,
                    index & 4 != 0,
                    index & 2 != 0,
                    index & 1 != 0
                ]))
                .get("key")
                .and_then(Value::as_str),
                Some(*key)
            );
        }
    }
}
