//! Reuse the established model-facing instructions with typed selections.
use crate::mode::control_text;

pub(super) fn accepted(draft: bool) -> &'static str {
    if draft {
        control_text::ACCEPT_DRAFT
    } else {
        control_text::ACCEPT
    }
}

pub(super) fn orphan() -> &'static str {
    control_text::ORPHAN
}

pub(super) fn check_after_input() -> &'static str {
    control_text::CHECK_INPUT
}

pub(super) fn check_after_tool() -> &'static str {
    control_text::CHECK_TOOL
}

pub(super) fn check() -> &'static str {
    control_text::CHECK
}
