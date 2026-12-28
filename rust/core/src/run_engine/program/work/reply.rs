//! What the host reports after one step of a child.
use super::{ChildId, Closed, Completion, Definition, Thrown, Ticket};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::program) struct Reply {
    pub(super) child: ChildId,
    pub(super) ticket: Ticket,
    /// Absent if a callback ignored the end of its program for too long.
    pub(super) completion: Option<Completion>,
    /// The program ended or was cancelled before this reply.
    pub(in crate::run_engine::program) closed: Option<Closed>,
    pub(super) fault: Option<Thrown>,
    pub(super) generation: Option<Definition>,
    pub(super) authority_error: Option<u32>,
    pub(super) at: u64,
}
