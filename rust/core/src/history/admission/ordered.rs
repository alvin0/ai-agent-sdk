//! Admission order is observable through duplicate claims, getters and the first error in a batch.
use super::index_codes::{END, START, SUMMARY};

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    User,
    Assistant,
    ToolCall,
    ToolResult,
    Start,
    Prune,
    Summary,
    End,
}

impl Kind {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "user" => Self::User,
            "assistant" => Self::Assistant,
            "tool-call" => Self::ToolCall,
            "tool-result" => Self::ToolResult,
            "compaction-start" => Self::Start,
            "compaction-prune" => Self::Prune,
            "compaction-summary" => Self::Summary,
            "compaction-end" => Self::End,
            _ => return None,
        })
    }

    pub(crate) fn admit<T: Entry>(self, entry: &mut T) -> Result<(), T::Error> {
        match self {
            Self::User => entry.message(),
            Self::Assistant => {
                entry.message()?;
                entry.check(Record::Assistant)
            }
            Self::ToolCall => {
                let id = entry.call_id()?;
                entry.check(Record::Call(id))
            }
            Self::ToolResult => {
                let id = entry.call_id()?;
                entry.message()?;
                entry.check(Record::Result(id))
            }
            Self::Prune => {
                entry.call_id()?;
                entry.check(Record::Prune)
            }
            Self::Start => {
                let id = entry.guard(START)?;
                entry.trigger(&["pressure", "context-overflow", "manual"])?;
                entry.timestamp()?;
                entry.record(id, START)
            }
            Self::Summary => {
                let id = entry.guard(SUMMARY)?;
                entry.check(Record::Summary)?;
                entry.record(id, SUMMARY)
            }
            Self::End => {
                let id = entry.guard(END)?;
                entry.status(&["completed", "failed"])?;
                entry.timestamp()?;
                entry.check(Record::End)?;
                let flags = match entry.terminal()? {
                    Terminal::Completed { error } => super::completed(error),
                    Terminal::Failed { completed_metrics } => super::failed(completed_metrics),
                };
                entry.finish(id, flags)
            }
        }
    }
}

pub(crate) enum Record<I> {
    Assistant,
    Call(I),
    Result(I),
    Prune,
    Summary,
    End,
}

pub(crate) enum Terminal {
    Completed { error: bool },
    Failed { completed_metrics: bool },
}

/// One staged record. A live object may yield a different value on a second observation.
/// The ID returned by each successful claim or guard stays attached through the final write.
pub(crate) trait Entry {
    type Id;
    type Error;

    fn message(&mut self) -> Result<(), Self::Error>;
    fn call_id(&self) -> Result<Self::Id, Self::Error>;
    fn check(&mut self, record: Record<Self::Id>) -> Result<(), Self::Error>;
    fn guard(&self, action: u32) -> Result<Self::Id, Self::Error>;
    fn trigger(&self, _choices: &[&str]) -> Result<(), Self::Error> {
        Ok(())
    }
    fn status(&self, _choices: &[&str]) -> Result<(), Self::Error> {
        Ok(())
    }
    fn timestamp(&self) -> Result<(), Self::Error>;
    fn record(&mut self, id: Self::Id, action: u32) -> Result<(), Self::Error>;
    fn terminal(&self) -> Result<Terminal, Self::Error>;
    fn finish(&mut self, id: Self::Id, flags: u32) -> Result<(), Self::Error>;
}
