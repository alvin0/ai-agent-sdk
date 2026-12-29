//! The work that owns an outstanding callback and the order in which
//! timeout and abandoned-program diagnostics surface.
use super::{Activity, Outstanding, ToolStage};

impl Activity {
    /// Assign each issued effect to its cancellation owner.
    pub fn from_effect(kind: &str) -> Self {
        match kind {
            "model" | "dispatchModel" => Self::Dispatch,
            "pull" | "closeModel" => Self::Stream,
            "maintain" => Self::Maintenance,
            "toolPolicy" => Self::Tool(ToolStage::Authorization),
            "prepareTool" | "startTool" | "executeTool" | "execute" | "settleTools" => Self::Tool(ToolStage::Execution),
            "toolAfter" => Self::Tool(ToolStage::Finalization),
            _ => Self::Other,
        }
    }

    /// Request the broker probe only if it can affect the result.
    pub fn on_abort(self, started: bool) -> &'static str {
        match self.outstanding(started, || Err(())) {
            Err(()) => "probe",
            Ok(Outstanding::Unsent) => "unsent",
            Ok(Outstanding::None) => "done",
            Ok(Outstanding::Model) => "model",
            Ok(Outstanding::Maintenance) => "maintenance",
            Ok(Outstanding::Tool(stage)) => stage.kind(),
            Ok(Outstanding::Continue) => "continue",
        }
    }
}

/// The next receipt needed to finish cancellation.
pub enum Drain {
    /// A nested call shares the deadline with its parent. Observe its error first.
    Nested(u8),
    /// Find the first active tool in submission order.
    Probe,
    /// Propagate the error retained by the program.
    Abandoned,
    /// Recover the settled receipts and mark any rejected callback.
    Receipts,
}

impl Drain {
    /// Give nested teardown one final clock tick, exactly once.
    pub fn next(settled: bool, nested: bool, abandoned: bool) -> Self {
        match (settled, nested, abandoned) {
            (false, true, _) => Self::Nested(1),
            (false, false, _) => Self::Probe,
            (true, _, true) => Self::Abandoned,
            (true, _, false) => Self::Receipts,
        }
    }
}
