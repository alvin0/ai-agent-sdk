//! Reconciles a context section without taking ownership of its host payload.

/// Facts read in order. Reading a fact can invoke a host accessor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ContextSectionFact {
    HasState = 0,
    HasLiveContent = 1,
    StringRevision = 2,
    StringText = 3,
    SameRevision = 4,
    SameText = 5,
    Bytes = 6,
}

/// The host write, adoption, or warning required for one section.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum ContextSectionDecision {
    Keep = 0,
    Retract = 1,
    Invalid = 2,
    AdoptRevision = 3,
    Oversized = 4,
    Write = 5,
}

pub const fn context_section_needs_resync(adopted: bool, same_generation: bool) -> bool {
    !adopted || !same_generation
}

fn truthy(value: f64) -> bool {
    value != 0.0 && !value.is_nan()
}

pub fn context_section_decision<E>(
    mut read: impl FnMut(ContextSectionFact) -> Result<f64, E>,
    max_text_bytes: f64,
) -> Result<ContextSectionDecision, E> {
    use ContextSectionDecision as Decision;
    use ContextSectionFact as Fact;

    if !truthy(read(Fact::HasState)?) {
        return if truthy(read(Fact::HasLiveContent)?) {
            Ok(Decision::Retract)
        } else {
            Ok(Decision::Keep)
        };
    }
    if !truthy(read(Fact::StringRevision)?) || !truthy(read(Fact::StringText)?) {
        return Ok(Decision::Invalid);
    }
    if truthy(read(Fact::HasLiveContent)?) {
        if truthy(read(Fact::SameRevision)?) {
            return Ok(Decision::Keep);
        }
        if truthy(read(Fact::SameText)?) {
            return Ok(Decision::AdoptRevision);
        }
    }
    if read(Fact::Bytes)? > max_text_bytes {
        return Ok(Decision::Oversized);
    }
    Ok(Decision::Write)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ContextSectionDecision as Decision;
    use ContextSectionFact as Fact;
    use std::convert::Infallible;

    #[test]
    fn disappearance_reads_only_presence_and_retraction_status() {
        let mut facts = Vec::new();
        let action = context_section_decision(
            |fact| {
                facts.push(fact);
                Ok::<_, Infallible>(f64::from(u8::from(fact == Fact::HasLiveContent)))
            },
            10.0,
        );
        assert_eq!(action, Ok(Decision::Retract));
        assert_eq!(facts, [Fact::HasState, Fact::HasLiveContent]);
    }

    #[test]
    fn adopts_the_revision_without_reading_byte_size() {
        let action = context_section_decision(
            |fact| match fact {
                Fact::HasState | Fact::StringRevision | Fact::StringText | Fact::HasLiveContent | Fact::SameText => {
                    Ok(1.0)
                }
                Fact::SameRevision => Ok(0.0),
                Fact::Bytes => Err("unexpected size read"),
            },
            10.0,
        );
        assert_eq!(action, Ok(Decision::AdoptRevision));
    }

    #[test]
    fn preserves_accessor_failure_and_resyncs_after_replacements() {
        let failure = context_section_decision(
            |fact| match fact {
                Fact::HasState => Ok(1.0),
                Fact::StringRevision => Err("host fault"),
                _ => Err("unexpected read"),
            },
            10.0,
        );
        assert_eq!(failure, Err("host fault"));
        assert!(context_section_needs_resync(false, true));
        assert!(context_section_needs_resync(true, false));
        assert!(!context_section_needs_resync(true, true));
    }
}
