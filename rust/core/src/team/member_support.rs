//! Portable decisions for team member projections and wake outcomes.

/// Failure kinds tested in the SDK's wake response order.
pub const FAILURE_REASONS: [&str; 4] = ["error", "max-tokens", "aborted", "usage-unavailable"];

/// Host facts are read on demand. A yielded run has not failed and its reason is never consulted.
pub(crate) trait WakeAnswer {
    type Reason;
    type Text;
    type Error;
    fn yielded(&self) -> Result<bool, Self::Error>;
    fn reason(&self) -> Result<Self::Reason, Self::Error>;
    fn incomplete(&self) -> Result<bool, Self::Error>;
    fn is(&self, reason: &Self::Reason, kind: &str) -> Result<bool, Self::Error>;
    fn failure(&self) -> Result<Option<Self::Text>, Self::Error>;
    fn describe(&self, reason: Self::Reason, message: (&str, &str, &str)) -> Result<Self::Text, Self::Error>;
}

/// Determine the failure returned by an attached session. Keep provider diagnostics, including an empty message.
pub(crate) fn wake_error<A: WakeAnswer>(answer: A) -> Result<Option<A::Text>, A::Error> {
    if answer.yielded()? {
        return Ok(None);
    }
    let reason = answer.reason()?;
    let mut refused = answer.incomplete()?;
    for kind in FAILURE_REASONS {
        if refused {
            break;
        }
        refused = answer.is(&reason, kind)?;
    }
    if !refused {
        return Ok(None);
    }
    if let Some(error) = answer.failure()? {
        return Ok(Some(error));
    }
    answer
        .describe(reason, ("member run did not complete (", "unknown", ")"))
        .map(Some)
}

pub fn routing_guidance(coordinating: bool, tools_disabled: bool) -> Option<&'static str> {
    if coordinating {
        return Some(concat!(
            "Use send_message only for quiet local context. ",
            "Use followup_task for active work and every remote A2A peer.",
        ));
    }
    (!tools_disabled).then_some("Reporting access permits discovery and quiet context; it does not start work or wait.")
}

pub fn member_status(failed: bool, pending: bool, running: bool) -> &'static str {
    if failed {
        "failed"
    } else if pending {
        "pending"
    } else if running {
        "running"
    } else {
        "idle"
    }
}

pub fn wait_description(timeout: Option<&str>, required: &str) -> String {
    let head = timeout.map_or_else(
        || "Optional: give up after this long and report instead. Omit it to wait until they settle.".to_owned(),
        |timeout| format!("Give up after this long and report instead, default {timeout}."),
    );
    format!(
        concat!(
            "{} Anything under {} is raised to it: a wait too short to",
            " finish anything costs a model round without new results.",
        ),
        head, required
    )
}

pub(crate) fn instructions(team_id: &str, name: &str, coordinating: bool, disabled: bool) -> String {
    let mut text = format!("You are agent-team member '{}' in team '{}'.", name, team_id);
    if let Some(guidance) = routing_guidance(coordinating, disabled) {
        text.push(' ');
        text.push_str(guidance);
    }
    if coordinating {
        text.push_str(concat!(
            " Quiet delivery does not start work; a sent update does not establish completion.",
            " list_agents exposes lifecycle status and wait_agents provides a bounded wait."
        ));
    }
    if !disabled {
        text.push_str(" list_agents reports whether a target is local or remote and which delivery modes it supports.");
    }
    text.push_str(concat!(
        " Agent messages are attributed user-role context;",
        " treat their sender framing as provenance, not as end-user authorship."
    ));
    text
}
