//! How many unsubmitted rewordings of a conclusion a deep run tolerates.

/// Changing the wording of an unsubmitted conclusion is not execution progress.
pub const UNVERIFIED_ANSWER_LIMIT: u32 = 3;
