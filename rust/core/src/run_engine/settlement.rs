//! Terminal publication, cleanup precedence and outstanding host work.

/// Waiting for outstanding host work.
pub mod drain;
/// Final publication and interruption.
pub mod publication;

/// Keep a failed run's cause unless a later teardown itself failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    /// Deliver the answer.
    Answer,
    /// Return the original failure.
    Failure,
    /// Report a failure to release the session.
    Release,
    /// Report a failure to close remaining work.
    Close,
}

/// A failed close supersedes a failed lease release. Both supersede the original outcome.
pub const fn terminal(failed: bool, release_failed: bool, close_failed: bool) -> Decision {
    if close_failed {
        Decision::Close
    } else if release_failed {
        Decision::Release
    } else if failed {
        Decision::Failure
    } else {
        Decision::Answer
    }
}

/// The pending part of a tool callback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToolStage {
    /// Waiting for permission.
    Authorization,
    /// Preparing or performing a call.
    Execution,
    /// Running completion callbacks.
    Finalization,
}

impl ToolStage {
    /// Stage label in diagnostics.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Authorization => "authorization",
            Self::Execution => "execution",
            Self::Finalization => "finalization",
        }
    }
}

/// Work that may still complete independently of the current task.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outstanding {
    /// No work is left.
    None,
    /// A request has an identity but has not been dispatched.
    Unsent,
    /// Recover the last provider read.
    Model,
    /// Maintenance owns its teardown deadline.
    Maintenance,
    /// Apply the teardown deadline to the remaining callbacks.
    Tool(ToolStage),
    /// A later effect may still have work.
    Continue,
}

/// Host capabilities relevant to interruption.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activity {
    /// Open a model call.
    Dispatch,
    /// Read or close the active model.
    Stream,
    /// A maintenance operation.
    Maintenance,
    /// An effect that can retain a tool callback.
    Tool(ToolStage),
    /// All other effects.
    Other,
}

impl Activity {
    /// Decide whether a caller must wait. An authorization broker may have started before dispatch.
    pub fn outstanding<E>(self, started: bool, broker: impl FnOnce() -> Result<bool, E>) -> Result<Outstanding, E> {
        use Outstanding::{Continue, Maintenance, Model, None, Tool, Unsent};
        Ok(match (self, started) {
            (Self::Dispatch, false) => Unsent,
            (Self::Tool(ToolStage::Authorization), false) if broker()? => Tool(ToolStage::Authorization),
            (_, false) => None,
            (Self::Dispatch | Self::Stream, true) => Model,
            (Self::Maintenance, true) => Maintenance,
            (Self::Tool(stage), true) => Tool(stage),
            (Self::Other, true) => Continue,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_precedence() {
        assert_eq!(terminal(true, true, true), Decision::Close);
        assert_eq!(terminal(true, true, false), Decision::Release);
        assert_eq!(terminal(true, false, false), Decision::Failure);
        assert_eq!(terminal(false, false, false), Decision::Answer);
    }

    #[test]
    fn only_an_unstarted_authorization_checks_the_broker() -> Result<(), String> {
        let unused = || Err(String::from("unnecessary lookup"));
        assert_eq!(Activity::Dispatch.outstanding(false, unused)?, Outstanding::Unsent);
        let policy = Activity::Tool(ToolStage::Authorization);
        assert_eq!(
            policy.outstanding(true, unused)?,
            Outstanding::Tool(ToolStage::Authorization)
        );
        assert_eq!(policy.outstanding(false, || Ok::<_, String>(false))?, Outstanding::None);
        assert_eq!(
            policy.outstanding(false, || Ok::<_, String>(true))?,
            Outstanding::Tool(ToolStage::Authorization)
        );
        Ok(())
    }
}
