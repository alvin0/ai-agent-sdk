//! Stateless host-facing part of the team coordinator. All stateful transitions
//! stay on TeamRun. Inputs are identity, liveness and callback outcomes visible
//! only to the host at the instant it performs an effect. The npm compiler
//! evaluates these functions over every row, including unreachable rows.

pub fn subscription([first, last, closed]: [bool; 3]) -> &'static str {
    match (first, last, closed) {
        (_, _, true) => "none",
        (true, false, _) => "enable",
        (false, true, _) => "disable",
        _ => "none",
    }
}

pub fn publish_delivery([closing, fault, accepted]: [bool; 3]) -> &'static str {
    match (closing, fault, accepted) {
        (true, _, _) => "retired",
        (false, false, _) => "continue",
        (false, true, true) => "reject",
        (false, true, false) => "preserve",
    }
}

pub fn member_wake([held, registered]: [bool; 2]) -> &'static str {
    if held || registered { "keep" } else { "closed" }
}

pub fn host_wait([ticket, closed]: [bool; 2]) -> &'static str {
    match (ticket, closed) {
        (false, _) => "released",
        (_, true) => "drop",
        _ => "finish",
    }
}

pub fn delivery_lease([aborted]: [bool; 1]) -> &'static str {
    if aborted { "discard" } else { "deliver" }
}

pub fn worker_lease([active, closed]: [bool; 2]) -> &'static str {
    match (active, closed) {
        (false, _) => "snapshot",
        (_, true) => "retired",
        _ => "wait",
    }
}

pub fn reuse_surface([shared, prior]: [bool; 2]) -> &'static str {
    match (shared, prior) {
        (false, _) => "create",
        (_, true) => "rebind",
        _ => "install",
    }
}
