//! How a child ended, and the end of the port after a child that no program can answer.
use super::{Admit, Status, Stop, ToolFailure, WireFault, Work, refusal, reject};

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

impl Work {
    /// Close the port for the rest of the program. The open child fails with
    /// the answer that the program reads.
    pub(super) fn refuse(&mut self, stop: Stop) -> Result<String, WireFault> {
        let answer = self.port.stop(stop);
        if let Admit::Refuse { code, message } = &answer {
            self.ending = Ending::failed(Some(ToolFailure {
                code: (*code).to_owned(),
                message: message.clone(),
            }));
        }
        refusal(answer)
    }

    /// A lifecycle hook stopped the run during this child. The program reads
    /// that reason, and it cannot start another child.
    pub(super) fn stopped(&mut self, message: String) -> Result<String, WireFault> {
        const CODE: &str = "LIFECYCLE_HOOK_STOP";
        self.port.stop(Stop::Fatal);
        self.ending = Ending::failed(Some(ToolFailure {
            code: CODE.into(),
            message: message.clone(),
        }));
        reject(CODE, message)
    }
}
