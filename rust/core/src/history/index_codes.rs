//! Compaction lifecycle codes shared by the Rust admission index and the npm validation facade.

pub const START: u32 = 1;
pub const SUMMARY: u32 = 2;
pub const END: u32 = 3;

pub const COMPLETED: u32 = 1;
pub const HAS_ERROR: u32 = 2;
pub const HAS_METRICS: u32 = 4;

pub const MISSING: u32 = 1;
pub const DUPLICATE_START: u32 = 2;
pub const DUPLICATE_SUMMARY: u32 = 3;
pub const AFTER_END: u32 = 4;
pub const DUPLICATE_END: u32 = 5;

pub const NO_SUMMARY: u32 = 1;
pub const UNEXPECTED_ERROR: u32 = 2;
pub const FAILED_WITH_METRICS: u32 = 3;

/// `COMPACTION`: the action a compaction guard checks.
pub const COMPACTION: &[(&str, u32)] = &[("start", START), ("summary", SUMMARY), ("end", END)];
/// `COMPACTION_STATE`: why a compaction event is out of order.
pub const COMPACTION_STATE: &[(&str, u32)] = &[
    ("missing", MISSING),
    ("duplicateStart", DUPLICATE_START),
    ("duplicateSummary", DUPLICATE_SUMMARY),
    ("afterEnd", AFTER_END),
    ("duplicateEnd", DUPLICATE_END),
];
/// `OUTCOME`: how a finished compaction is reported.
pub const OUTCOME: &[(&str, u32)] = &[
    ("noSummary", NO_SUMMARY),
    ("unexpectedError", UNEXPECTED_ERROR),
    ("failedWithMetrics", FAILED_WITH_METRICS),
];
/// `END_FACT`: flags describing a compaction end event.
pub const END_FACT: &[(&str, u32)] = &[
    ("completed", COMPLETED),
    ("hasError", HAS_ERROR),
    ("hasMetrics", HAS_METRICS),
];
