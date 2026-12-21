//! Numeric codes the JavaScript host and the mode policy exchange; the npm facade states the name tables.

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ProgressDecision {
    Ignore,
    Apply,
    InvalidateCompletion,
}

/// `ModeFact` names, in discriminant order.
pub const MODE_FACTS: &[(&str, Fact)] = &[
    ("yieldOverride", Fact::YieldOverride),
    ("continueWithContext", Fact::ContinueWithContext),
    ("completed", Fact::Completed),
    ("canContinue", Fact::CanContinue),
    ("hasCompletion", Fact::HasCompletion),
    ("hasDraft", Fact::HasDraft),
    ("alreadyNudged", Fact::AlreadyNudged),
    ("markerReply", Fact::MarkerReply),
    ("markerText", Fact::MarkerText),
    ("userAborted", Fact::UserAborted),
    ("incrementAnswers", Fact::IncrementAnswers),
    ("hasText", Fact::HasText),
    ("yielded", Fact::Yielded),
    ("concluded", Fact::Concluded),
    ("budgetExhausted", Fact::BudgetExhausted),
    ("forcedFinal", Fact::ForcedFinal),
    ("hasImage", Fact::HasImage),
    ("exactlyOneSubmission", Fact::ExactlyOneSubmission),
    ("validSiblings", Fact::ValidSiblings),
    ("dispatched", Fact::Dispatched),
    ("isSubmission", Fact::IsSubmission),
    ("completionExempt", Fact::CompletionExempt),
    ("submissionError", Fact::SubmissionError),
    ("accepted", Fact::Accepted),
];

/// `DeepModeDecision` names, in discriminant order.
pub const DEEP_MODE_DECISIONS: &[(&str, DeepModeDecision)] = &[
    ("ignore", DeepModeDecision::Ignore),
    ("honorHook", DeepModeDecision::HonorHook),
    ("nudgeOrphan", DeepModeDecision::NudgeOrphan),
    ("promptWithDraft", DeepModeDecision::PromptWithDraft),
    ("promptWithoutDraft", DeepModeDecision::PromptWithoutDraft),
];

/// `ProgressDecision` names, in discriminant order.
pub const PROGRESS_DECISIONS: &[(&str, ProgressDecision)] = &[
    ("ignore", ProgressDecision::Ignore),
    ("apply", ProgressDecision::Apply),
    ("invalidateCompletion", ProgressDecision::InvalidateCompletion),
];
