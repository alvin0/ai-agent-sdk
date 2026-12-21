//! Projection of team control-plane events onto the composed runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Projection {
    Hide,
    Forward,
    Attached,
    Linked,
    Message,
    Run(&'static str),
    Failed,
}

#[must_use]
pub fn projection(kind: &str) -> Projection {
    match kind {
        "team-progress" => Projection::Forward,
        "member-attached" => Projection::Attached,
        "member-linked" => Projection::Linked,
        "message-accepted" => Projection::Message,
        "member-run-start" => Projection::Run("member-run-start"),
        "member-run-end" | "member-run-cancelled" => Projection::Run("member-run-end"),
        "member-run-error" => Projection::Failed,
        _ => Projection::Hide,
    }
}

#[must_use]
pub fn close_failure(aborted: bool) -> (&'static str, &'static str) {
    if aborted {
        ("Runtime team close wait was aborted", "TEAM_CLOSE_ABORTED")
    } else {
        ("Runtime team did not close within 30000ms", "TEAM_DISPOSE_TIMEOUT")
    }
}
