//! One decision for each live control effect, including the receipt from
//! a competing clock or interrupt. Member names and errors stay with the host.
use serde::{Deserialize, Serialize};

/// Facts supplied by the owner of the live controls.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Operation {
    Delivery {
        source: Source,
        terminal: bool,
        aborted: bool,
    },
    SetupFailure {
        aborted: bool,
        attached: bool,
    },
    Control {
        member: u32,
        tool: String,
        closed: bool,
        store: bool,
        board: bool,
    },
    Cancelled {
        tool: String,
    },
    Setups {
        pending: usize,
        delivering: bool,
    },
    Wait {
        available: Vec<bool>,
        timing: Option<f64>,
    },
    Deadline {
        expired: bool,
        cancelled: bool,
        own: bool,
    },
    Interrupt {
        interrupted: bool,
        aborted: bool,
        threw: bool,
        own: bool,
    },
}

/// A waiting host invokes callbacks in target order, even when it only
/// needs one of them to finish.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub(crate) enum Action {
    Discard,
    Deliver,
    Cancelled,
    CancelSetup,
    Closed,
    Store,
    Change { lead: bool, create: bool },
    Execute { lead: bool },
    Abort,
    RecordAbort,
    Setups,
    Delivery,
    Complete,
    Select { indices: Vec<usize>, delay: Option<f64> },
    Throw,
    Interrupted,
    TimedOut,
}

impl Operation {
    /// Decide which callback may run or which competing receipt to publish.
    pub(crate) fn resolve(self) -> Action {
        match self {
            Self::Delivery {
                source,
                terminal,
                aborted,
            } => source.receipt(terminal, aborted),
            Self::SetupFailure {
                aborted: true,
                attached: true,
            } => Action::CancelSetup,
            Self::SetupFailure { .. } => Action::Throw,
            Self::Control { closed: true, .. } => Action::Closed,
            Self::Control {
                member,
                tool,
                store,
                board,
                ..
            } => route(member, &tool, store, board),
            Self::Cancelled { tool } if tool == "spawnBatch" => Action::RecordAbort,
            Self::Cancelled { .. } => Action::Abort,
            Self::Setups {
                pending: 0,
                delivering: true,
            } => Action::Delivery,
            Self::Setups { pending: 0, .. } => Action::Complete,
            Self::Setups { .. } => Action::Setups,
            Self::Wait { available, timing } => select(available, timing),
            Self::Deadline {
                expired: true,
                cancelled: false,
                own: true,
            } => Action::TimedOut,
            Self::Deadline { .. } => Action::Throw,
            Self::Interrupt {
                interrupted: true,
                aborted: false,
                threw,
                own,
            } if !threw || own => Action::Interrupted,
            Self::Interrupt { threw: true, .. } => Action::Throw,
            Self::Interrupt { .. } => Action::Complete,
        }
    }
}

fn route(member: u32, tool: &str, store: bool, board: bool) -> Action {
    let lead = member == 0;
    match tool {
        "memoryRead" | "memoryNote" if store => Action::Store,
        key if store && key.starts_with("board") => Action::Store,
        "taskCreate" | "taskUpdate" if board => Action::Change {
            lead,
            create: tool == "taskCreate",
        },
        _ => Action::Execute { lead },
    }
}

fn select(available: Vec<bool>, timing: Option<f64>) -> Action {
    let indices: Vec<_> = available
        .into_iter()
        .enumerate()
        .filter_map(|(i, live)| live.then_some(i))
        .collect();
    // The timer must be a positive whole number of milliseconds.
    let delay = timing
        .filter(|_| !indices.is_empty())
        .map(|ms| (ms + 0.5).floor().max(1.0));
    Action::Select { indices, delay }
}

/// A sender can be satisfying a setup dependency or sending directly.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Source {
    Mail,
    Setup,
    Start,
}

impl Source {
    fn receipt(self, terminal: bool, aborted: bool) -> Action {
        match self {
            Self::Mail if crate::run_engine::team_decisions::delivery_lease([aborted]) == "discard" => Action::Discard,
            Self::Mail => Action::Deliver,
            _ if terminal => Action::Discard,
            // The worker itself reports an interrupted run, once.
            Self::Start if aborted => Action::Cancelled,
            _ => Action::Deliver,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Operation};

    #[test]
    fn cancellation_beats_a_simultaneous_deadline() {
        for cancelled in [true, false] {
            let expiry = Operation::Deadline {
                expired: true,
                cancelled,
                own: true,
            };
            assert_eq!(
                expiry.resolve(),
                if cancelled { Action::Throw } else { Action::TimedOut }
            );
        }
        let other = Operation::Deadline {
            expired: true,
            cancelled: false,
            own: false,
        };
        assert_eq!(other.resolve(), Action::Throw);
    }

    #[test]
    fn only_the_steering_error_is_an_interrupt() {
        let interrupt = |own| {
            Operation::Interrupt {
                interrupted: true,
                aborted: false,
                threw: true,
                own,
            }
            .resolve()
        };
        assert_eq!(interrupt(true), Action::Interrupted);
        assert_eq!(interrupt(false), Action::Throw);
    }

    #[test]
    fn batches_record_an_aborted_spawn() {
        let cancel = |tool: &str| Operation::Cancelled { tool: tool.to_owned() }.resolve();
        assert_eq!(cancel("spawnBatch"), Action::RecordAbort);
        assert_eq!(cancel("taskCreate"), Action::Abort);
    }

    #[test]
    fn a_deadline_needs_a_live_target() {
        let wait = |available| {
            Operation::Wait {
                available,
                timing: Some(0.1),
            }
            .resolve()
        };
        assert_eq!(
            wait(vec![false]),
            Action::Select {
                indices: vec![],
                delay: None
            }
        );
        assert_eq!(
            wait(vec![false, true, true]),
            Action::Select {
                indices: vec![1, 2],
                delay: Some(1.0)
            }
        );
    }
}
