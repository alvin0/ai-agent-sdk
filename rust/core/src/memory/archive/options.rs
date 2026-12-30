//! Public optimizer settings and archive requests.

/// Limits for one optimizer. Capacities and byte limits are positive. No callbacks are installed by default.
#[derive(Clone, Copy, Debug)]
pub struct ContextOptimizerOptions {
    /// Pack retained outputs above this UTF-8 size. Defaults to 10 KiB.
    pub observation_threshold_bytes: u32,
    /// Preview size including its header. Defaults to 1 KiB. Minimum 256 bytes.
    pub summary_bytes: u32,
    /// Full model exposures before packing a large observation. Defaults to two.
    pub full_requests: u32,
    /// Maximum retained observations. Defaults to 64.
    pub max_observations: u32,
    /// Maximum distinct milestones submitted over the optimizer lifetime. Defaults to 128.
    pub max_milestones: u32,
    /// Consider a log for reduction above this UTF-8 size. Defaults to 4 KiB.
    pub reduction_threshold_bytes: u32,
}

impl Default for ContextOptimizerOptions {
    fn default() -> Self {
        Self {
            observation_threshold_bytes: 10 * 1024,
            summary_bytes: 1024,
            full_requests: 2,
            max_observations: 64,
            max_milestones: 128,
            reduction_threshold_bytes: 4 * 1024,
        }
    }
}

impl ContextOptimizerOptions {
    pub(in crate::memory) fn limits(self) -> [(&'static str, &'static str, u32); 6] {
        [
            (
                "observationThresholdBytes",
                "threshold",
                self.observation_threshold_bytes,
            ),
            ("summaryBytes", "summaryBytes", self.summary_bytes),
            ("fullRequests", "fullRequests", self.full_requests),
            ("maxObservations", "maxObservations", self.max_observations),
            ("maxMilestones", "maxMilestones", self.max_milestones),
            (
                "reductionThresholdBytes",
                "reductionThreshold",
                self.reduction_threshold_bytes,
            ),
        ]
    }
}

/// One completed span proposed by the application. An archive is required to replace messages.
#[derive(Clone, Debug)]
pub struct ContextMilestone {
    /// Unique ID, up to 128 bytes. Reusing a skipped ID is an error.
    pub id: String,
    /// Nonempty summary, up to 8192 bytes.
    pub summary: String,
    /// Inclusive journal position. The first visible message is always pinned.
    pub through_seq: u32,
    /// Expected remaining turns. Must be positive.
    pub remaining_turns: u32,
    /// Nonnegative cost of summarizing and storing this span.
    pub compaction_cost: f64,
    /// Cost per historical token per turn. Defaults to one.
    pub history_token_cost: Option<f64>,
}
