//! The same store protocol is used by model tools and application commands.
//! Each ticket is owned by one in-flight operation, including when the caller cancels it.
use super::super::{controls, coordinator::memory::Command};
use super::{Error, ManagedMemoryNote, Moment, Team};
use crate::run_engine::{
    Completion, EffectId,
    agent::{Receipts, StoreOperation, StoredMemory},
};
use crate::team::forum::{BoardAnswer, BoardQuery};
use crate::team::journal::{Receipt, Request, Step};

/// An admitted model operation held until the coordinator receives its last store receipt.
pub struct StoreTool {
    id: EffectId,
    command: Command,
}

impl StoreTool {
    pub(super) fn new(id: EffectId, command: Command) -> Self {
        Self { id, command }
    }

    /// Split the serial store work from the suspended turn's continuation.
    pub fn split(self) -> (TeamStoreCommand, StoreContinuation) {
        (TeamStoreCommand(self.command), StoreContinuation(self.id))
    }
}

/// The effect address of a tool that needs a store.
pub struct StoreContinuation(EffectId);

impl StoreContinuation {
    /// Deliver the same admitted value or refusal as the wire tool.
    pub fn finish(self, result: TeamStoreResult, at: Moment) -> Result<Receipts, Error> {
        let result = match result.0 {
            Ok(value) => controls::rendered(value.render())?,
            Err(Error::Tool { code, message }) => {
                let mut failure = controls::failure(&code, message);
                failure.admitted = false;
                failure
            }
            Err(error) => return Err(error),
        };
        Ok(Receipts {
            model: None,
            estimate: None,
            at,
            replies: vec![Completion::Tool {
                id: self.0,
                result: Box::new(result),
            }],
        })
    }
}

/// Final answer after the store policy has accepted or rejected a change.
pub struct TeamStoreResult(pub(super) Result<Step, Error>);

impl TeamStoreResult {
    /// Take the published channel result after any required store receipt.
    pub fn answer(self) -> Result<BoardAnswer, Error> {
        match self.0? {
            Step::Board(answer) => Ok(answer),
            _ => Err(Error::host("missing board answer")),
        }
    }
    /// For commands without a return value, propagate only the coordinator error.
    pub fn finish(self) -> Result<(), Error> {
        self.0.map(drop)
    }
}

/// An application action or a continuation from a previous store call.
pub struct TeamStoreCommand(pub(super) Command);

impl TeamStoreCommand {
    /// Act for a named local member of the team.
    pub fn channel(actor: impl Into<String>, query: BoardQuery, now: Moment) -> Self {
        Self(Command::Channel {
            actor: actor.into(),
            query,
            at: now.at,
        })
    }
    /// Load enabled stores in coordinator order. Already opened stores do no work.
    pub fn open() -> Self {
        Self(Command::Open)
    }

    /// Submit a lead-authored note for validation and conditional publication.
    pub fn note(note: ManagedMemoryNote, now: Moment) -> Self {
        Self(Command::Note { note, at: now.at })
    }
}

/// Receipt address for exactly one read or conditional write.
pub struct StoreTicket {
    board: bool,
    id: u32,
}

impl StoreTicket {
    /// True for the message board, false for shared notes.
    pub fn board(&self) -> bool {
        self.board
    }
    fn settle(self, result: Receipt) -> TeamStoreCommand {
        TeamStoreCommand(Command::Journal {
            board: self.board,
            id: self.id,
            result,
        })
    }

    /// Return a missing record or a complete, revisioned snapshot for validation.
    pub fn loaded(self, record: Option<StoredMemory>) -> TeamStoreCommand {
        self.settle(match record {
            Some(record) => Receipt::Loaded(record.revision, record.snapshot),
            None => Receipt::Missing,
        })
    }

    /// Report a successful compare-and-swap with the revision returned by the store.
    pub fn committed(self, revision: String) -> TeamStoreCommand {
        self.settle(Receipt::Committed(revision))
    }

    /// Report a store error or a cancelled operation. The binding policy decides whether to continue.
    pub fn failed(self, cancelled: bool) -> TeamStoreCommand {
        self.settle(Receipt::Failed { cancelled })
    }
}

/// The next store effect or the final result. The coordinator lock need not span a store call.
pub enum TeamStoreStep {
    /// Dispatch one call and return its ticket with the receipt.
    Call(StoreTicket, StoreOperation),
    /// Resume the caller with the final answer.
    Done(TeamStoreResult),
}

impl Team {
    /// Start or resume a shared operation on the same journal used by the team tools.
    pub fn store_step(&mut self, command: TeamStoreCommand) -> Result<TeamStoreStep, Error> {
        let result = match self.state.0.transact(command.0) {
            Ok(Step::Call {
                request: Request { id, operation },
                board,
            }) => return Ok(TeamStoreStep::Call(StoreTicket { id, board }, operation)),
            Ok(step) => Ok(step),
            Err((code, message)) => Err(Error::Tool {
                code: code.to_owned(),
                message: message.to_owned(),
            }),
        };
        Ok(TeamStoreStep::Done(TeamStoreResult(result)))
    }
}
