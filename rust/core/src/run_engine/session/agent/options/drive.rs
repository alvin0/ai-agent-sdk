//! Select the work limits and publication facts for a newly opened run.
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session) struct Preparation {
    kinds: String,
    skills: bool,
    programs: bool,
    runtime: bool,
    callbacks: bool,
    caller: bool,
}

impl Preparation {
    pub(in crate::run_engine::session) fn resolve(&self) -> u32 {
        let simple = !(self.skills || self.programs || self.runtime || self.callbacks || self.caller);
        rules(&self.kinds) + 16 * u32::from(simple)
    }
}

/// The rules that the options and limits of a session switch on. Each letter is
/// the kind of one value: the renderer, the turn time, the token limit, the
/// ledger, the stream events and the response bytes. "-" is null.
pub(crate) fn rules(kinds: &str) -> u32 {
    let mut kinds = kinds.chars();
    let mut next = || kinds.next().unwrap_or('u');
    let [render, duration, tokens, ledger, events, bytes] = std::array::from_fn(|_| next());
    let flags = [
        render == 'f',
        duration == 'n',
        tokens == 'n' || !matches!(ledger, 'u' | '-'),
        events != 'u' || bytes != 'u',
    ];
    flags.iter().rev().fold(0, |bits, &flag| bits * 2 + u32::from(flag))
}

#[cfg(test)]
mod tests {
    use super::rules;

    #[test]
    fn the_kinds_of_the_options_decide_the_rules_of_a_run() {
        assert_eq!(rules("uuuuuu"), 0);
        assert_eq!(rules("fuuuuu"), 1);
        assert_eq!(rules("ouuuuu"), 0);
        assert_eq!(rules("unuuuu"), 2);
        assert_eq!(rules("u-u-uu"), 0);
        assert_eq!(rules("uunuuu"), 4);
        assert_eq!(rules("uuuouu"), 4);
        // An explicit null is a limit that the caller set.
        assert_eq!(rules("uuuu-u"), 8);
        assert_eq!(rules("fnnonn"), 15);
    }
}
