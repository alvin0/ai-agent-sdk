//! Select the owner of a team control before invoking a host callback.

/// The local session responsible for the control and its lifecycle hooks.
pub enum Owner<T> {
    /// The lead always acts on its own controls.
    Lead,
    /// A worker must still own its admission.
    Worker(T),
    /// The member lost its attachment before dispatch.
    Closed,
}

impl<T> Owner<T> {
    /// Resolve a local address. No worker lookup is needed for the lead.
    pub fn resolve<E>(lead: bool, lookup: impl FnOnce() -> Result<Option<T>, E>) -> Result<Self, E> {
        if lead {
            Ok(Self::Lead)
        } else {
            Ok(lookup()?.map_or(Self::Closed, Self::Worker))
        }
    }

    /// Board commands report the public collaboration error for all failed member lookups.
    pub fn collaboration(self, lead: impl FnOnce() -> T, name: impl FnOnce() -> String) -> Result<T, String> {
        match self {
            Self::Lead => Ok(lead()),
            Self::Worker(member) => Ok(member),
            Self::Closed => Err(crate::team::board_tools::unknown_member(&name())),
        }
    }
}

/// A team cannot start a summary write after close or without a memory store.
pub fn memory<T>(store: Option<T>, closing: bool) -> Result<T, &'static str> {
    store.filter(|_| !closing).ok_or("team memory unavailable")
}

/// The lead loses its control tools at the terminal transition.
pub enum Catalog {
    /// No controls may run.
    Empty,
    /// Read the active member's grants.
    Active,
}

impl Catalog {
    /// Select the tool source at the instant the host requests a catalog.
    pub fn for_lead(terminal: bool) -> Self {
        if terminal { Self::Empty } else { Self::Active }
    }
}

/// Steps for ending a group. The first error cancels the join during interruption.
/// Once interruption succeeds all lifecycle endings are awaited.
pub enum GroupStep {
    /// Interrupt all pending turns.
    Cancel,
    /// End attached sessions even if another ending fails.
    End,
}

impl GroupStep {
    /// Issue in order. End is optional for groups without lifecycle callbacks.
    pub fn sequence() -> [Self; 2] {
        [Self::Cancel, Self::End]
    }

    /// Select how the host joins this step's effects.
    pub fn join(self, empty: bool) -> Option<Join> {
        match self {
            Self::Cancel => Some(Join::FailFast),
            Self::End if empty => None,
            Self::End => Some(Join::AllSettled),
        }
    }
}

/// Failure handling for parallel group effects.
pub enum Join {
    /// Propagate the first failure.
    FailFast,
    /// Wait for all effects and isolate failures.
    AllSettled,
}
