//! How a child ended, and the end of the port after a child that no program can answer.
use super::{
    super::{Closed, child::Child},
    Admit, Fault, Status, Stop, Thrown, ToolFailure, WireFault, Work, port_fault, refusal, reject,
};

/// How the last child ended, for its public span.
#[derive(Clone)]
pub(in crate::run_engine) struct Ending {
    pub(in crate::run_engine) status: Status,
    pub(in crate::run_engine) failure: Option<ToolFailure>,
}

impl Ending {
    pub(in crate::run_engine::program) const fn failed(failure: Option<ToolFailure>) -> Self {
        Self {
            status: Status::Error,
            failure,
        }
    }
}

/// What a child says after the end of its program. A child behind its checkpoint never starts.
fn cancelled(child: &Child) -> ToolFailure {
    let message = if child.at_checkpoint() {
        Closed::Cancelled.refusal().1
    } else {
        "the call was cancelled"
    };
    ToolFailure {
        extra: Default::default(),
        code: "TOOL_ABORTED".into(),
        message: message.into(),
    }
}

impl Work {
    /// Close the port for the rest of the program. The open child fails with
    /// the answer that the program reads.
    pub(super) fn refuse<T: super::Publish>(&mut self, stop: Stop) -> Result<T, WireFault> {
        let answer = self.port.stop(stop);
        if let Admit::Refuse { code, message } = &answer {
            self.ending = Ending::failed(Some(ToolFailure {
                extra: Default::default(),
                code: (*code).to_owned(),
                message: message.clone(),
            }));
        }
        refusal(answer)
    }

    /// The program ended or was cancelled during this child. A callback that ignores
    /// this ends the run too.
    pub(super) fn cut<T: super::Publish>(&mut self, closed: Closed, deaf: Option<Thrown>) -> Result<T, WireFault> {
        let (code, message) = closed.refusal();
        let child = &self
            .active
            .as_ref()
            .ok_or(WireFault::Run(Fault::CompletionOrder))?
            .child;
        self.port.settled(child.identity()).map_err(port_fault)?;
        self.approval.cut(deaf.is_some());
        let failure = if let Some(thrown) = deaf {
            self.port.stop(Stop::Fatal);
            let failure = thrown.failure();
            self.fatal.get_or_insert(thrown);
            if matches!(closed, Closed::Cancelled) {
                // The run ends before anybody hears how this child ended.
                return reject(code, message.into());
            }
            failure
        } else {
            cancelled(child)
        };
        self.active = None;
        self.ending = Ending {
            status: Status::Aborted,
            failure: Some(failure),
        };
        reject(code, message.into())
    }

    /// A lifecycle hook stopped the run during this child. The program reads
    /// that reason, and it cannot start another child.
    pub(super) fn stopped<T: super::Publish>(&mut self, message: String) -> Result<T, WireFault> {
        const CODE: &str = "LIFECYCLE_HOOK_STOP";
        self.port.stop(Stop::Fatal);
        self.stop.get_or_insert_with(|| message.clone());
        self.ending = Ending::failed(Some(ToolFailure {
            extra: Default::default(),
            code: CODE.into(),
            message: message.clone(),
        }));
        reject(CODE, message)
    }
}
