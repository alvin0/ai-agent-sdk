//! Shared bit assignments for host descriptor packets and Rust admission.
pub(super) const NON_FINITE: u32 = 1;
pub(super) const UNDEFINED: u32 = 2;
pub(super) const BIGINT: u32 = 4;
pub(super) const FUNCTION: u32 = 8;
pub(super) const SYMBOL: u32 = 16;
pub(super) const EXOTIC: u32 = 32;
pub(super) const ARRAY_SUBCLASS: u32 = 64;
pub(super) const EXTRA_KEYS: u32 = 128;
pub(super) const ACCESSOR: u32 = 256;
pub(super) const HIDDEN: u32 = 512;
pub(super) const SYMBOL_KEY: u32 = 1024;
pub(super) const MISSING: u32 = 2048;
pub(super) const BACK_EDGE: u32 = 4096;
pub(super) const NON_INDEX_LENGTH: u32 = 8192;
