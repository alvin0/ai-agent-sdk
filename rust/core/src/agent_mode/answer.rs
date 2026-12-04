use std::fmt;

pub mod marker;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum AnswerFact {
    HasOnlyText,
    Exact,
    Cut,
    Prefix,
    StopCandidate,
    Embedded,
    TurnEnd,
    Candidate,
    HasHeld,
    ToolCall,
    TerminalChanged,
    HasDraft,
    KeptRestored,
    Deep,
    HasToolCalls,
    HasText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerPhase {
    Message,
    Held,
    TerminalCut,
    TerminalRestore,
    Ordinary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidAnswerPhase;

impl fmt::Display for InvalidAnswerPhase {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid agent answer phase")
    }
}

impl std::error::Error for InvalidAnswerPhase {}

impl TryFrom<u32> for AnswerPhase {
    type Error = InvalidAnswerPhase;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Message),
            1 => Ok(Self::Held),
            2 => Ok(Self::TerminalCut),
            3 => Ok(Self::TerminalRestore),
            4 => Ok(Self::Ordinary),
            _ => Err(InvalidAnswerPhase),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum AnswerDirective {
    Pass,
    Hold,
    Flush,
    Drop,
    KeepBare,
    KeepEmbedded,
    MarkCut,
    Restore,
    Sanitize,
    Draft,
}

type Reader<'a, E> = dyn FnMut(AnswerFact) -> Result<f64, E> + 'a;

fn is<E>(read: &mut Reader<'_, E>, fact: AnswerFact) -> Result<bool, E> {
    read(fact).map(|answer| answer != 0.0 && !answer.is_nan())
}

pub fn hold_marker_text(prefix: bool, leading_marker: bool) -> bool {
    prefix || leading_marker
}

/// Directs answer streaming and terminal restoration without owning host text or events.
pub fn answer_directive<E>(
    phase: AnswerPhase,
    mut read: impl FnMut(AnswerFact) -> Result<f64, E>,
) -> Result<AnswerDirective, E> {
    match phase {
        AnswerPhase::Message => marker_message(&mut read),
        AnswerPhase::Held => held_events(&mut read),
        AnswerPhase::TerminalCut => terminal_cut(&mut read),
        AnswerPhase::TerminalRestore => terminal_restore(&mut read),
        AnswerPhase::Ordinary => ordinary_message(&mut read),
    }
}

fn marker_message<E>(read: &mut Reader<'_, E>) -> Result<AnswerDirective, E> {
    let bare = is(read, AnswerFact::HasOnlyText)?
        && (is(read, AnswerFact::Exact)? || (is(read, AnswerFact::Cut)? && is(read, AnswerFact::Prefix)?));
    read(AnswerFact::StopCandidate)?;
    if bare {
        Ok(AnswerDirective::KeepBare)
    } else if is(read, AnswerFact::Embedded)? {
        Ok(AnswerDirective::KeepEmbedded)
    } else {
        Ok(AnswerDirective::Flush)
    }
}

fn held_events<E>(read: &mut Reader<'_, E>) -> Result<AnswerDirective, E> {
    if is(read, AnswerFact::TurnEnd)? && is(read, AnswerFact::Candidate)? && is(read, AnswerFact::Prefix)? {
        return Ok(AnswerDirective::Drop);
    }
    if is(read, AnswerFact::TurnEnd)? || is(read, AnswerFact::ToolCall)? {
        Ok(AnswerDirective::Flush)
    } else {
        Ok(AnswerDirective::Hold)
    }
}

fn terminal_cut<E>(read: &mut Reader<'_, E>) -> Result<AnswerDirective, E> {
    Ok(
        if is(read, AnswerFact::Candidate)? && is(read, AnswerFact::HasHeld)? && is(read, AnswerFact::Prefix)? {
            AnswerDirective::MarkCut
        } else {
            AnswerDirective::Pass
        },
    )
}

fn terminal_restore<E>(read: &mut Reader<'_, E>) -> Result<AnswerDirective, E> {
    Ok(
        if is(read, AnswerFact::TerminalChanged)?
            && is(read, AnswerFact::HasDraft)?
            && !is(read, AnswerFact::KeptRestored)?
        {
            AnswerDirective::Restore
        } else {
            AnswerDirective::Pass
        },
    )
}

fn ordinary_message<E>(read: &mut Reader<'_, E>) -> Result<AnswerDirective, E> {
    if is(read, AnswerFact::Embedded)? {
        return Ok(AnswerDirective::Sanitize);
    }
    Ok(
        if is(read, AnswerFact::Deep)? && !is(read, AnswerFact::HasToolCalls)? && is(read, AnswerFact::HasText)? {
            AnswerDirective::Draft
        } else {
            AnswerDirective::Pass
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{AnswerDirective, AnswerFact, AnswerPhase, answer_directive, hold_marker_text};

    #[test]
    fn drops_only_a_held_prefix_at_turn_end() {
        let directive = answer_directive(AnswerPhase::Held, |fact| match fact {
            AnswerFact::TurnEnd | AnswerFact::Candidate | AnswerFact::Prefix => Ok(1.0),
            _ => Err(fact),
        });
        assert_eq!(directive, Ok(AnswerDirective::Drop));
        assert!(hold_marker_text(false, true));
        assert!(!hold_marker_text(false, false));
    }

    #[test]
    fn ends_candidate_before_checking_embedded_text() {
        let mut facts = Vec::new();
        let directive = answer_directive(AnswerPhase::Message, |fact| {
            facts.push(fact);
            Ok::<_, ()>(match fact {
                AnswerFact::HasOnlyText | AnswerFact::Embedded => 1.0,
                _ => 0.0,
            })
        });
        assert_eq!(directive, Ok(AnswerDirective::KeepEmbedded));
        assert_eq!(
            facts,
            [
                AnswerFact::HasOnlyText,
                AnswerFact::Exact,
                AnswerFact::Cut,
                AnswerFact::StopCandidate,
                AnswerFact::Embedded,
            ]
        );
    }
}
