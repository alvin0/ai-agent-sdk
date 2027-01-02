//! Validation order for adapter-resolved model metadata.

/// Missing metadata is valid. For a declared list check uniqueness before reading its entries.
pub fn invalid_capability<E>(
    present: bool,
    duplicates: impl FnOnce() -> Result<bool, E>,
    invalid: impl FnOnce() -> Result<bool, E>,
) -> Result<bool, E> {
    Ok(present && (duplicates()? || invalid()?))
}

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Copy)]
#[repr(u32)]
pub enum MetadataFact {
    ProviderMatches,
    IdMatches,
    NameIsString,
    NameIsEmpty,
    HasContext,
    ContextWindow,
    CurrentContextWindow,
    HasDefaultOutput,
    DefaultOutput,
    CurrentDefaultOutput,
    ContextMaximum,
    ContextDefault,
    StandardPriceInputTokens,
    HasContextMaximum,
    ContextWindowAboveMaximum,
    ContextDefaultAboveMaximum,
    HasMaxOutput,
    MaxOutput,
    CurrentMaxOutput,
    DefaultOutputAboveMaximum,
    DefaultOutputClosesContext,
    MaxOutputClosesContext,
    HasReasoning,
    ReasoningIsEmpty,
    ReasoningDuplicates,
    ReasoningHasInvalidEntry,
    InvalidInputModalities,
    InvalidOutputModalities,
    InvalidNativeTools,
}

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum MetadataValidation {
    Valid,
    Identity,
    ContextWindow,
    DefaultOutput,
    ContextPolicy,
    ContextCeiling,
    MaxOutput,
    OutputCeiling,
    InputHeadroom,
    Reasoning,
    InputModalities,
    OutputModalities,
    NativeTools,
}

fn flag<E>(read: &mut impl FnMut(MetadataFact) -> Result<f64, E>, fact: MetadataFact) -> Result<bool, E> {
    read(fact).map(|value| value != 0.0)
}

fn safe_integer(value: f64) -> bool {
    value.abs() <= MAX_SAFE_INTEGER && value.fract() == 0.0
}

fn invalid_capacity<E>(
    read: &mut impl FnMut(MetadataFact) -> Result<f64, E>,
    present: MetadataFact,
    candidate: MetadataFact,
    current: MetadataFact,
) -> Result<bool, E> {
    Ok(flag(read, present)? && (!safe_integer(read(candidate)?) || read(current)? <= 0.0))
}

fn check_limits<E>(read: &mut impl FnMut(MetadataFact) -> Result<f64, E>) -> Result<MetadataValidation, E> {
    use MetadataFact as Fact;
    use MetadataValidation as Validation;

    if invalid_capacity(read, Fact::HasContext, Fact::ContextWindow, Fact::CurrentContextWindow)? {
        return Ok(Validation::ContextWindow);
    }
    if invalid_capacity(
        read,
        Fact::HasDefaultOutput,
        Fact::DefaultOutput,
        Fact::CurrentDefaultOutput,
    )? {
        return Ok(Validation::DefaultOutput);
    }
    for fact in [
        Fact::ContextMaximum,
        Fact::ContextDefault,
        Fact::StandardPriceInputTokens,
    ] {
        let value = read(fact)?;
        if value != f64::NEG_INFINITY && (!safe_integer(value) || value <= 0.0) {
            return Ok(Validation::ContextPolicy);
        }
    }
    if flag(read, Fact::HasContextMaximum)?
        && (flag(read, Fact::ContextWindowAboveMaximum)? || flag(read, Fact::ContextDefaultAboveMaximum)?)
    {
        return Ok(Validation::ContextCeiling);
    }
    if invalid_capacity(read, Fact::HasMaxOutput, Fact::MaxOutput, Fact::CurrentMaxOutput)? {
        return Ok(Validation::MaxOutput);
    }
    if flag(read, Fact::HasDefaultOutput)?
        && flag(read, Fact::HasMaxOutput)?
        && flag(read, Fact::DefaultOutputAboveMaximum)?
    {
        return Ok(Validation::OutputCeiling);
    }
    if (flag(read, Fact::HasContext)?
        && flag(read, Fact::HasDefaultOutput)?
        && flag(read, Fact::DefaultOutputClosesContext)?)
        || (flag(read, Fact::HasContext)?
            && flag(read, Fact::HasMaxOutput)?
            && flag(read, Fact::MaxOutputClosesContext)?)
    {
        return Ok(Validation::InputHeadroom);
    }
    Ok(Validation::Valid)
}

/// Select the first invalid field. Live values stay in the host and each
/// fact is requested at the original property access boundary.
pub fn validate<E>(mut read: impl FnMut(MetadataFact) -> Result<f64, E>) -> Result<MetadataValidation, E> {
    use MetadataFact as Fact;
    use MetadataValidation as Validation;

    if !flag(&mut read, Fact::ProviderMatches)?
        || !flag(&mut read, Fact::IdMatches)?
        || !flag(&mut read, Fact::NameIsString)?
        || flag(&mut read, Fact::NameIsEmpty)?
    {
        return Ok(Validation::Identity);
    }
    let limits = check_limits(&mut read)?;
    if limits != Validation::Valid {
        return Ok(limits);
    }
    if flag(&mut read, Fact::HasReasoning)?
        && (flag(&mut read, Fact::ReasoningIsEmpty)?
            || flag(&mut read, Fact::ReasoningDuplicates)?
            || flag(&mut read, Fact::ReasoningHasInvalidEntry)?)
    {
        return Ok(Validation::Reasoning);
    }
    for (fact, issue) in [
        (Fact::InvalidInputModalities, Validation::InputModalities),
        (Fact::InvalidOutputModalities, Validation::OutputModalities),
        (Fact::InvalidNativeTools, Validation::NativeTools),
    ] {
        if flag(&mut read, fact)? {
            return Ok(issue);
        }
    }
    Ok(Validation::Valid)
}

impl MetadataValidation {
    #[must_use]
    pub fn reason(self) -> Option<&'static str> {
        Some(match self {
            Self::Valid => return None,
            Self::Identity => "mismatched identity",
            Self::ContextWindow => "a non-positive context window",
            Self::DefaultOutput => "a non-positive defaultMaxTokens",
            Self::ContextPolicy => "invalid context policy",
            Self::ContextCeiling => "contextWindow above maxContextWindow",
            Self::MaxOutput => "a non-positive maxOutputTokens",
            Self::OutputCeiling => "defaultMaxTokens above maxOutputTokens",
            Self::InputHeadroom => "no input headroom",
            Self::Reasoning => "empty or duplicated reasoning efforts",
            Self::InputModalities => "invalid input modalities",
            Self::OutputModalities => "invalid output modalities",
            Self::NativeTools => "invalid native tools",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{MetadataFact as Fact, MetadataValidation as Validation, validate};

    #[test]
    fn validates_first_reads_and_rereads_only_after_a_safe_integer() {
        let mut reads = Vec::new();
        for (value, expected) in [(1.5, false), (9_007_199_254_740_992.0, false), (0.0, true)] {
            reads.clear();
            let plan = validate(|fact| {
                reads.push(fact as u32);
                match fact {
                    Fact::ProviderMatches | Fact::IdMatches | Fact::NameIsString | Fact::HasContext => Ok(1.0),
                    Fact::NameIsEmpty | Fact::CurrentContextWindow => Ok(0.0),
                    Fact::ContextWindow => Ok(value),
                    _ => Err(()),
                }
            });
            assert_eq!(plan, Ok(Validation::ContextWindow));
            assert_eq!(reads.contains(&(Fact::CurrentContextWindow as u32)), expected);
        }
    }

    #[test]
    fn preserves_callback_errors_and_stops_at_a_mismatched_provider() {
        assert_eq!(validate(|_| Err("accessor failed")), Err("accessor failed"));
        assert_eq!(
            validate(|fact| if matches!(fact, Fact::ProviderMatches) {
                Ok(0.0)
            } else {
                Err(())
            }),
            Ok(Validation::Identity)
        );
    }
}
