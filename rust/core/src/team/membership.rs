//! Roster changes and the projection of a member's collaboration instructions.
use super::{managed_prompt::Tools, member_support, validation};
use crate::io::bridge::policy::Fault;

/// Validate before looking up an address. A sender may request tools before attachment.
pub(crate) fn address(name: &str) -> Result<(), Fault> {
    let label = "A2A member name";
    let name = validation::required_text(Some(name), label)?;
    validation::validate_member_name(name, label)
}

/// A missing entry is a prospective member and gets the full routing guidance.
pub(crate) fn instructions(team: &str, name: &str, member: Option<(Tools, Option<&str>)>) -> String {
    let (tools, extra) = member.unwrap_or((DEFAULT_ACCESS, None));
    let mut prompt = member_support::instructions(
        team,
        name,
        matches!(tools, Tools::Full),
        matches!(tools, Tools::Disabled),
    );
    if let Some(extra) = extra {
        prompt.push(' ');
        prompt.push_str(extra);
    }
    prompt
}

/// Detachment must succeed before changing the retained result or announcing a departure.
pub(crate) enum Departure<T> {
    Remove,
    Archive(T),
    Closed,
}

pub(crate) fn detach<T>(previous: Option<T>) -> impl Iterator<Item = Departure<T>> {
    [Departure::Remove]
        .into_iter()
        .chain(previous.map(Departure::Archive))
        .chain([Departure::Closed])
}

/// The disposal event observes an empty roster while listeners and results are still available.
pub(crate) enum Clear {
    Roster,
    Disposed,
    Mailbox,
    Coordination,
    Release,
}

pub(crate) fn clear() -> impl Iterator<Item = Clear> {
    use Clear::{Coordination, Disposed, Mailbox, Release, Roster};
    [Roster, Disposed, Mailbox, Coordination, Release].into_iter()
}

/// Classify explicit local settings before joining, disabled takes precedence.
pub(crate) fn access(disabled: bool, reporting: bool) -> Tools {
    let Ok(level) = member_support::access(disabled, || Ok::<_, std::convert::Infallible>(reporting));
    level
}

/// An unattached member has full access unless explicitly restricted.
pub(crate) const DEFAULT_ACCESS: Tools = Tools::Full;
