//! Image retention limits and the default placeholder; the npm facade is generated from these.

/// The largest `imageRetention.keepLatest` a session accepts.
pub const MAX_IMAGE_RETENTION_KEEP_LATEST: f64 = 100_000.0;
/// Placeholder text longer than this many UTF-16 units is truncated.
pub const MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS: usize = 512;
/// Model-facing text identical for every pruned image unless a factory is supplied.
pub const DEFAULT_IMAGE_RETENTION_PLACEHOLDER: &str = "[Image omitted by retention policy.]";
