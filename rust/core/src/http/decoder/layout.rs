//! Ordered u32 columns shared with the host packet readers. Carry lengths
//! count bytes, while event lengths count JS UTF-16 code units.
pub(super) const CARRY: [&str; 2] = ["state", "fault"];
pub(super) const HEADER: [&str; 3] = ["status", "comments", "count"];
pub(super) const EVENT: [&str; 2] = ["event", "data"];
pub(super) const RESUME: u32 = 1 << 31;
pub(super) const MISSING_NAME: u32 = u32::MAX;
pub(super) const WORD: usize = size_of::<u32>();
pub(super) const HEADER_BYTES: usize = HEADER.len() * WORD;
pub(super) const EVENT_BYTES: usize = EVENT.len() * WORD;
pub(super) const CARRY_BYTES: usize = CARRY.len() * WORD;
