//! A host owns the cancellation scopes and the suspended worker effects.
//! The coordinator controls which generation may start, settle or be displaced.
use super::{ready, register};
use serde::{Deserialize, Serialize};

/// A live effect has a single owner until its promise settles.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Worker {
    Register {
        previous: Option<u32>,
        generation: u32,
    },
    Ready {
        attached: bool,
        started: bool,
    },
    Launch {
        aborted: bool,
        wake: bool,
        prepared: bool,
        hosted: bool,
    },
    Failed {
        closed: bool,
        current: bool,
    },
    Cancel {
        started: Vec<bool>,
        #[serde(default)]
        disposing: bool,
    },
}

/// The timer for an unprepared worker begins after the setup receipt.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub(crate) enum Work {
    Error { message: &'static str },
    Proceed,
    Stop,
    Execute { setup: bool, send: bool, wake: bool },
    Release { indices: Vec<usize>, detach: bool },
}

impl Worker {
    /// Issue at most one command for this worker generation.
    pub(crate) fn resolve(self) -> Work {
        match self {
            Self::Register { previous, generation } => match register(previous.unwrap_or_default(), generation) {
                Ok(()) => Work::Proceed,
                Err(message) => Work::Error { message },
            },
            Self::Ready { attached, started } => match ready(attached, started) {
                Ok(_) => Work::Proceed,
                Err(message) => Work::Error { message },
            },
            Self::Launch { aborted: true, .. } => Work::Stop,
            Self::Launch {
                wake, prepared, hosted, ..
            } => Work::Execute {
                setup: !prepared,
                send: hosted && !wake,
                wake,
            },
            Self::Failed {
                closed: false,
                current: true,
            } => Work::Proceed,
            Self::Failed { .. } => Work::Stop,
            Self::Cancel { started, disposing } => Work::Release {
                detach: crate::run_engine::resident::TeamObserver::Worker.detach_previous(disposing),
                indices: started
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, started)| (!started).then_some(i))
                    .collect(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Work, Worker};

    #[test]
    fn cancel_releases_only_unstarted_members() {
        let command = Worker::Cancel {
            started: vec![false, true, true, false],
            disposing: false,
        };
        assert_eq!(
            command.resolve(),
            Work::Release {
                indices: vec![0, 3],
                detach: false
            }
        );
    }

    #[test]
    fn wakes_never_send_the_initial_task_again() {
        let cancelled = Worker::Launch {
            aborted: true,
            wake: false,
            prepared: false,
            hosted: false,
        };
        assert_eq!(cancelled.resolve(), Work::Stop);
        let launch = Worker::Launch {
            aborted: false,
            wake: true,
            prepared: true,
            hosted: true,
        };
        assert_eq!(
            launch.resolve(),
            Work::Execute {
                setup: false,
                send: false,
                wake: true
            }
        );
    }

    #[test]
    fn superseded_generations_cannot_publish_a_start_failure() {
        for (closed, current) in [(false, false), (true, true), (true, false)] {
            assert_eq!(Worker::Failed { closed, current }.resolve(), Work::Stop);
        }
    }
}
