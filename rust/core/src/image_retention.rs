//! Image pruning windows and byte accounting for host-projected placeholders.

use std::{fmt, ops::Range};

/// The limit counts either the latest images to keep or the oldest to prune.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageRetentionWindow {
    KeepLatest,
    PruneUpTo,
}

/// The host traverses and replaces at most this many images in traversal order.
pub fn image_retention_window(image_count: f64, limit: f64, window: ImageRetentionWindow) -> f64 {
    if image_count.is_nan() || limit.is_nan() {
        return f64::NAN;
    }
    match window {
        ImageRetentionWindow::KeepLatest if image_count.is_finite() && limit.is_finite() => excess(image_count, limit),
        ImageRetentionWindow::KeepLatest => positive_bytes(image_count - limit),
        ImageRetentionWindow::PruneUpTo => image_count.min(limit),
    }
}

/// Both the journal and the request keep a suffix of the same size.
pub(crate) fn excess<T>(count: T, keep: T) -> T
where
    T: PartialOrd + Default + std::ops::Sub<Output = T>,
{
    if count <= keep { T::default() } else { count - keep }
}

pub(crate) fn allocate<T>(retained: T, overflow: T) -> [T; 2]
where
    T: PartialOrd + Copy + std::ops::Sub<Output = T>,
{
    let stored = if retained < overflow { retained } else { overflow };
    [stored, overflow - stored]
}

/// Spend any retention overflow on existing entries before new writes.
pub fn allocate_history_image_overflow(retained: f64, added: f64, keep_latest: f64) -> [f64; 2] {
    let overflow = image_retention_window(retained + added, keep_latest, ImageRetentionWindow::KeepLatest);
    allocate(retained, overflow)
}

/// Savings from one projection. Duplicate receipts affect bytes only.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImageRetentionSummary {
    pub images_pruned: f64,
    pub bytes_saved: f64,
    pub serialized_bytes_delta: f64,
}

impl ImageRetentionSummary {
    pub const fn as_numbers(self) -> [f64; 3] {
        [self.images_pruned, self.bytes_saved, self.serialized_bytes_delta]
    }

    fn add_images(&mut self, deltas: &[f64]) {
        for &delta in deltas {
            self.images_pruned += 1.0;
            self.bytes_saved += positive_bytes(delta);
            self.serialized_bytes_delta += delta;
        }
    }
}

fn positive_bytes(delta: f64) -> f64 {
    if delta.is_nan() || delta > 0.0 { delta } else { 0.0 }
}

/// Duplicate receipt positions must be inside the supplied batch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidImageReceipt;

impl fmt::Display for InvalidImageReceipt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid image retention receipt range")
    }
}

impl std::error::Error for InvalidImageReceipt {}

/// Reduces host-measured byte deltas. The duplicate receipt folds as a single
/// contribution between its primary message and later additional context.
pub fn summarize_image_retention(
    deltas: &[f64],
    receipt: Range<usize>,
) -> Result<ImageRetentionSummary, InvalidImageReceipt> {
    let before = deltas.get(..receipt.start).ok_or(InvalidImageReceipt)?;
    let after = deltas.get(receipt.end..).ok_or(InvalidImageReceipt)?;
    let receipt = deltas.get(receipt).ok_or(InvalidImageReceipt)?;
    let mut summary = ImageRetentionSummary::default();
    let mut duplicates = ImageRetentionSummary::default();
    summary.add_images(before);
    duplicates.add_images(receipt);
    summary.bytes_saved += duplicates.bytes_saved;
    summary.serialized_bytes_delta += duplicates.serialized_bytes_delta;
    summary.add_images(after);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_windows_without_expanding_the_prune_budget() {
        assert_eq!(image_retention_window(6.0, 2.0, ImageRetentionWindow::KeepLatest), 4.0);
        assert_eq!(image_retention_window(2.0, 6.0, ImageRetentionWindow::KeepLatest), 0.0);
        assert_eq!(image_retention_window(2.0, 6.0, ImageRetentionWindow::PruneUpTo), 2.0);
        assert!(image_retention_window(9.0, f64::NAN, ImageRetentionWindow::PruneUpTo).is_nan());
    }

    #[test]
    fn receipt_bytes_count_without_a_second_image_charge() {
        let summary = summarize_image_retention(&[50.0, 50.0, -4.0], 1..2);
        assert_eq!(summary.map(ImageRetentionSummary::as_numbers), Ok([2.0, 100.0, 96.0]));
        assert_eq!(summarize_image_retention(&[], 0..1), Err(InvalidImageReceipt));
    }
}
