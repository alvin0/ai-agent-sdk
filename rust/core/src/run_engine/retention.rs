//! Session-level policy and journal statistics, shared by typed and packet sessions.
use super::{history_log::Images, image_text::Placeholder};
use crate::history::image_constants::MAX_IMAGE_RETENTION_KEEP_LATEST;
use serde::Serialize;
use std::{fmt, sync::Arc};

/// Whether earlier images also disappear from saved history.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImagePersistence {
    /// Keep the original journal. Only model requests are projected.
    #[default]
    Keep,
    /// Replace pruned images in stored entries and all later snapshots.
    DropPruned,
}

impl ImagePersistence {
    #[cfg(feature = "js-glue")]
    pub(crate) fn check(value: Option<&str>) -> Result<(), &'static str> {
        if value.is_some_and(|value| Self::Keep.kind() == value || Self::DropPruned.kind() == value) {
            return Ok(());
        }
        Err("imageRetention.persist must be 'keep' or 'drop-pruned'")
    }

    /// Stable name used in snapshots and the binding.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::DropPruned => "drop-pruned",
        }
    }
}

/// Metadata for a placeholder. No image bytes, URL or file ID reach the callback.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRetentionInfo {
    /// Original source kind, including provider extensions.
    pub source_kind: String,
    /// MIME type for inline base64 data, absent for references.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Original detail preference when one was supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// UTF-8 byte count of the original serialized block.
    pub serialized_bytes: usize,
}

pub(super) type Factory = Arc<dyn Fn(&ImageRetentionInfo) -> Option<String> + Send + Sync>;

/// Project older images to text. With no policy a session retains all images.
#[derive(Clone)]
pub struct ImageRetention {
    latest: u32,
    persist: ImagePersistence,
    factory: Option<Factory>,
}

impl fmt::Debug for ImageRetention {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageRetention")
            .field("keep_latest", &self.latest)
            .field("persist", &self.persist)
            .field("custom", &self.factory.is_some())
            .finish()
    }
}

/// Additional pruning performed for a model request. Both values default to zero.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ImageRetentionMetrics {
    /// Number of images replaced by placeholders.
    pub images_pruned: usize,
    /// UTF-8 bytes saved by these replacements.
    pub bytes_saved: usize,
}

impl ImageRetention {
    /// Number of recent images retained, supplied when creating the policy.
    pub const fn keep_latest(&self) -> u32 {
        self.latest
    }

    /// Whether persistence is affected. The default is [ImagePersistence::Keep].
    pub const fn persistence(&self) -> ImagePersistence {
        self.persist
    }

    pub(super) fn current(latest: u32, drops: bool, placeholder: &Placeholder) -> Self {
        let persist = if drops {
            ImagePersistence::DropPruned
        } else {
            ImagePersistence::Keep
        };
        Self {
            latest,
            persist,
            factory: placeholder.factory(),
        }
    }

    /// Keep the newest 0 to 100,000 images. The session validates the limit when opened.
    pub const fn new(keep_latest: u32) -> Self {
        Self {
            latest: keep_latest,
            persist: ImagePersistence::Keep,
            factory: None,
        }
    }

    /// Choose how to store pruned images. The default is to keep the original journal.
    pub const fn persist(mut self, value: ImagePersistence) -> Self {
        self.persist = value;
        self
    }

    /// Render once per omitted image in this session. None selects the default placeholder.
    /// Text is limited to 512 UTF-16 units. The callback runs synchronously on the calling thread.
    pub fn placeholder(
        mut self,
        render: impl Fn(&ImageRetentionInfo) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        self.factory = Some(Arc::new(render));
        self
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        check_window(Some(f64::from(self.latest)))
    }

    pub(super) fn policy(&self) -> Images {
        Images {
            keep_latest: self.latest,
            drop_pruned: self.persist == ImagePersistence::DropPruned,
            placeholder: self.factory.clone().map(Placeholder::native).unwrap_or_default(),
            persisted: Default::default(),
            requested: Default::default(),
        }
    }
}

pub(crate) fn check_window(count: Option<f64>) -> Result<(), String> {
    if count.is_some_and(|n| n.fract() == 0. && (0.0..=f64::from(MAX_IMAGE_RETENTION_KEEP_LATEST)).contains(&n)) {
        return Ok(());
    }
    Err(format!(
        "imageRetention.keepLatest must be an integer from 0 to {MAX_IMAGE_RETENTION_KEEP_LATEST}"
    ))
}

/// Cumulative image statistics for a session. A restored session starts its own counters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageRetentionSnapshot {
    /// Configured size of the newest-image window.
    pub keep_latest: u32,
    /// Storage policy. Defaults to keeping originals.
    pub persist: ImagePersistence,
    /// Images currently stored in the journal, including hidden rows.
    pub images_retained: usize,
    /// Alias of request_images_pruned.
    pub images_pruned: usize,
    /// Alias of request_bytes_saved.
    pub bytes_saved: usize,
    /// Total substitutions across model requests, including repeated projections.
    pub request_images_pruned: usize,
    /// UTF-8 bytes avoided in requests.
    pub request_bytes_saved: usize,
    /// Images removed from the journal. Zero with Keep.
    pub persisted_images_pruned: usize,
    /// UTF-8 bytes avoided in saved history. Zero with Keep.
    pub persisted_bytes_saved: usize,
}
