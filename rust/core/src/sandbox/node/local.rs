pub const DENY_BASELINE: &str = "a deny-by-default read baseline is enforced by fence(policy), not by the kernel \
     profiles: neither bubblewrap nor Seatbelt is given the system paths a program \
     needs to start, so an allow-list profile cannot be built here";

pub fn enforcement(complete: bool, reached: &str) -> &str {
    if complete { reached } else { "partial" }
}

pub fn enforcement_detail(reached: &str, required: &str, execution: bool) -> Option<String> {
    let rank = |level| {
        ["fence-only", "partial", "full"]
            .iter()
            .position(|entry| *entry == level)
    };
    let subject = if execution { "execution" } else { "host" };
    match (rank(reached), rank(required)) {
        (Some(reached_rank), Some(required_rank)) if reached_rank < required_rank => Some(format!(
            "this {subject} reaches '{reached}' enforcement and the deployment requires '{required}'"
        )),
        _ => None,
    }
}
