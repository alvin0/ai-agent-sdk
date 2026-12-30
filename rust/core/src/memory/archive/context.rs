//! A projection sees exactly the journal that produced the before-step effect.
//! Capture lightweight references for lookups. Only an archiver needs a persistent snapshot.
use super::{Message, id};
use crate::run_engine::{HistoryEntry, HistorySnapshot, HistorySurfaceNode};
use std::{collections::HashMap, fmt, sync::Arc};

/// Inputs for one projection. The journal remains owned by the session while the host is awaiting callbacks.
pub struct ProjectionInput {
    pub(super) owner: Option<String>,
    pub(super) names: HashMap<String, String>,
    pub(super) through: u64,
    pub(super) surface: Vec<(u64, Arc<Message>)>,
    pub(super) snapshot: Option<HistorySnapshot>,
}

impl fmt::Debug for ProjectionInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProjectionInput")
            .field("through", &self.through)
            .finish_non_exhaustive()
    }
}

impl ProjectionInput {
    pub(crate) fn capture<'a>(
        rows: impl Iterator<Item = &'a HistoryEntry>,
        surface: impl Iterator<Item = HistorySurfaceNode<'a>>,
        snapshot: Option<HistorySnapshot>,
    ) -> Self {
        let mut owner = None;
        let mut names = HashMap::new();
        let mut through = 0;
        for row in rows {
            if owner.is_none() {
                owner = row.message().map(|message| id(message).to_owned());
            }
            if let Some((call, name)) = row.invocation() {
                names.insert(call.to_owned(), name.to_owned());
            }
            through = u64::from(row.seq.value());
        }
        let surface = surface
            .map(|row| (u64::from(row.seq.value()), row.message.clone()))
            .collect();
        Self {
            owner,
            names,
            through,
            surface,
            snapshot,
        }
    }
}

/// Whether a session needs a journal projection for its optimizer. Defaults to disabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Projection {
    /// No optimizer. Pass the application decision through.
    #[default]
    Disabled,
    /// Prepare with original message references and tool names.
    Messages,
    /// Also capture the complete journal for an archive operation.
    Archive,
}
