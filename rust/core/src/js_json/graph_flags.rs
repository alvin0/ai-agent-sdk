//! Shared bit assignments for host descriptor packets and Rust admission.
pub(crate) const NON_FINITE: u32 = 1;
pub(crate) const UNDEFINED: u32 = 2;
pub(crate) const BIGINT: u32 = 4;
pub(crate) const FUNCTION: u32 = 8;
pub(crate) const SYMBOL: u32 = 16;
pub(crate) const EXOTIC: u32 = 32;
pub(crate) const ARRAY_SUBCLASS: u32 = 64;
pub(crate) const EXTRA_KEYS: u32 = 128;
pub(crate) const ACCESSOR: u32 = 256;
pub(crate) const HIDDEN: u32 = 512;
pub(crate) const SYMBOL_KEY: u32 = 1024;
pub(crate) const MISSING: u32 = 2048;
pub(crate) const BACK_EDGE: u32 = 4096;
pub(crate) const NON_INDEX_LENGTH: u32 = 8192;
