//! Convert linked relay failures to the public team error contract.
use super::{Fault, ManagedFault, Rejection, WireFault};

pub(super) fn linked_mailbox_limit(limit: u32, unit: &'static str) -> ManagedFault {
    argument(
        "TEAM_MAILBOX_LIMIT",
        format!("A2A team reached its {limit}-{unit} mailbox limit"),
    )
}

pub(super) fn unknown(name: &str) -> ManagedFault {
    argument("TEAM_UNKNOWN_MEMBER", format!("unknown A2A member '{name}'"))
}

pub(super) fn argument(code: &'static str, message: String) -> ManagedFault {
    ManagedFault::Argument { code, message }
}

pub(super) fn rejection(name: String, error: Rejection) -> ManagedFault {
    match error {
        Rejection::Unknown => unknown(&name),
        Rejection::Duplicate => argument(
            "TEAM_DUPLICATE_MEMBER",
            format!("A2A member '{name}' is already attached"),
        ),
        Rejection::Capacity => argument("TEAM_MEMBER_LIMIT", "maximum A2A members reached".into()),
        Rejection::Exhausted => WireFault::Run(Fault::IdExhausted).into(),
        Rejection::Running => argument(
            "TEAM_MEMBER_RUNNING",
            format!("cannot detach running A2A member '{name}'"),
        ),
        _ => argument("TEAM_INVALID_MEMBER", format!("invalid A2A member '{name}': {error:?}")),
    }
}
