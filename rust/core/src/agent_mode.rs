/// Facts read lazily from the host. Reading one can invoke a JavaScript getter
/// or mutate the observable turn state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Fact {
    YieldOverride,
    ContinueWithContext,
    Completed,
    CanContinue,
    HasCompletion,
    HasDraft,
    AlreadyNudged,
    MarkerReply,
    MarkerText,
    UserAborted,
    IncrementAnswers,
    HasText,
    Yielded,
    Concluded,
    BudgetExhausted,
    ForcedFinal,
    HasImage,
    ExactlyOneSubmission,
    ValidSiblings,
    Dispatched,
    IsSubmission,
    CompletionExempt,
    SubmissionError,
    Accepted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum DeepModeDecision {
    Ignore,
    HonorHook,
    NudgeOrphan,
    PromptWithDraft,
    PromptWithoutDraft,
}

type Reader<'a, E> = dyn FnMut(Fact) -> Result<f64, E> + 'a;

fn is<E>(read: &mut Reader<'_, E>, fact: Fact) -> Result<bool, E> {
    read(fact).map(|value| value != 0.0 && !value.is_nan())
}

fn needs_orphan_prompt<E>(read: &mut Reader<'_, E>) -> Result<bool, E> {
    Ok(is(read, Fact::Completed)?
        && is(read, Fact::CanContinue)?
        && is(read, Fact::HasCompletion)?
        && !is(read, Fact::HasDraft)?
        && !is(read, Fact::AlreadyNudged)?
        && is(read, Fact::MarkerReply)?
        && is(read, Fact::MarkerText)?)
}

fn needs_self_check<E>(read: &mut Reader<'_, E>) -> Result<bool, E> {
    Ok(is(read, Fact::Completed)?
        && is(read, Fact::CanContinue)?
        && !is(read, Fact::HasCompletion)?
        && !is(read, Fact::UserAborted)?)
}

pub fn deep_mode_decision<E>(mut read: impl FnMut(Fact) -> Result<f64, E>, limit: f64) -> Result<DeepModeDecision, E> {
    if is(&mut read, Fact::YieldOverride)? || is(&mut read, Fact::ContinueWithContext)? {
        return Ok(DeepModeDecision::HonorHook);
    }
    if needs_orphan_prompt(&mut read)? {
        return Ok(DeepModeDecision::NudgeOrphan);
    }
    if !needs_self_check(&mut read)? || read(Fact::IncrementAnswers)? >= limit {
        return Ok(DeepModeDecision::Ignore);
    }
    if is(&mut read, Fact::HasText)? && !is(&mut read, Fact::MarkerText)? {
        Ok(DeepModeDecision::PromptWithDraft)
    } else {
        Ok(DeepModeDecision::PromptWithoutDraft)
    }
}

fn basic_completion<E>(read: &mut Reader<'_, E>) -> Result<bool, E> {
    Ok(is(read, Fact::Concluded)?
        || (is(read, Fact::Completed)? && (is(read, Fact::HasText)? || is(read, Fact::HasImage)?)))
}

fn deep_completion<E>(read: &mut Reader<'_, E>) -> Result<bool, E> {
    Ok(is(read, Fact::HasCompletion)?
        && !is(read, Fact::UserAborted)?
        && (is(read, Fact::Completed)?
            || is(read, Fact::Concluded)?
            || (is(read, Fact::BudgetExhausted)? && is(read, Fact::ForcedFinal)?))
        && is(read, Fact::HasText)?)
}

pub fn completion_eligible<E>(basic: bool, mut read: impl FnMut(Fact) -> Result<f64, E>) -> Result<bool, E> {
    if is(&mut read, Fact::Yielded)? {
        return Ok(false);
    }
    if basic {
        basic_completion(&mut read)
    } else {
        deep_completion(&mut read)
    }
}

pub fn submission_allowed<E>(mut read: impl FnMut(Fact) -> Result<f64, E>) -> Result<bool, E> {
    Ok(is(&mut read, Fact::ExactlyOneSubmission)? && is(&mut read, Fact::ValidSiblings)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ProgressDecision {
    Ignore,
    Apply,
    InvalidateCompletion,
}

pub fn progress_decision<E>(
    candidate: bool,
    mut read: impl FnMut(Fact) -> Result<f64, E>,
) -> Result<ProgressDecision, E> {
    if candidate {
        return Ok(
            if is(&mut read, Fact::IsSubmission)?
                && !is(&mut read, Fact::SubmissionError)?
                && is(&mut read, Fact::Accepted)?
            {
                ProgressDecision::Apply
            } else {
                ProgressDecision::Ignore
            },
        );
    }
    if !is(&mut read, Fact::Dispatched)? || is(&mut read, Fact::IsSubmission)? || is(&mut read, Fact::CompletionExempt)?
    {
        return Ok(ProgressDecision::Ignore);
    }
    Ok(if is(&mut read, Fact::HasCompletion)? {
        ProgressDecision::InvalidateCompletion
    } else {
        ProgressDecision::Apply
    })
}

#[cfg(test)]
mod tests {
    use super::{DeepModeDecision, Fact, ProgressDecision, completion_eligible, deep_mode_decision, progress_decision};

    #[test]
    fn repeats_lazy_reads_before_requesting_self_check() {
        let mut reads = Vec::new();
        let outcome = deep_mode_decision(
            |fact| {
                reads.push(fact);
                Ok::<_, ()>(match fact {
                    Fact::Completed | Fact::CanContinue | Fact::HasText => 1.0,
                    Fact::IncrementAnswers => 2.0,
                    _ => 0.0,
                })
            },
            3.0,
        );
        assert_eq!(outcome, Ok(DeepModeDecision::PromptWithDraft));
        assert_eq!(
            reads,
            [
                Fact::YieldOverride,
                Fact::ContinueWithContext,
                Fact::Completed,
                Fact::CanContinue,
                Fact::HasCompletion,
                Fact::Completed,
                Fact::CanContinue,
                Fact::HasCompletion,
                Fact::UserAborted,
                Fact::IncrementAnswers,
                Fact::HasText,
                Fact::MarkerText,
            ]
        );
    }

    #[test]
    fn stops_early_and_preserves_reader_failures() {
        assert_eq!(
            completion_eligible(true, |fact| match fact {
                Fact::Yielded => Ok(0.0),
                Fact::Concluded => Ok(1.0),
                _ => Err(fact),
            }),
            Ok(true)
        );
        assert_eq!(
            progress_decision(false, |fact| match fact {
                Fact::Dispatched => Ok(1.0),
                Fact::IsSubmission => Ok(0.0),
                _ => Err(fact),
            }),
            Err(Fact::CompletionExempt)
        );
        assert_eq!(
            progress_decision(true, |fact| match fact {
                Fact::IsSubmission => Ok(1.0),
                Fact::SubmissionError => Ok(1.0),
                _ => Err(fact),
            }),
            Ok(ProgressDecision::Ignore)
        );
    }
}
pub mod answer;
pub mod definition;
