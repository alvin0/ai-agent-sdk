//! Stable decision opcodes shared with the generated runtime facade.

pub const ROUTE: u32 = 0;
pub const CATALOG: u32 = 1;
pub const ROW: u32 = 2;
pub const SNAPSHOT: u32 = 3;
pub const PREPARED: u32 = 4;
pub const COVERAGE: u32 = 5;
pub const FINISH_STATUS: u32 = 7;

pub const MODEL_RUNTIME_DECISIONS: [(&str, u32); 7] = [
    ("route", ROUTE),
    ("catalog", CATALOG),
    ("row", ROW),
    ("snapshot", SNAPSHOT),
    ("prepared", PREPARED),
    ("coverage", COVERAGE),
    ("finishStatus", FINISH_STATUS),
];
