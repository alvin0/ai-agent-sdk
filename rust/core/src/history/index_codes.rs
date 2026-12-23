//! Compaction lifecycle codes of the history admission index.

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
