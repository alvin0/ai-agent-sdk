//! The linked transport owns I/O and returns only one completion to the mailbox.
use super::super::resident::LinkedAgentResult;
use super::{ContentBlock, Delivery, Fault, Mailbox, Message, Prepared, RawValue, Record};
use crate::run_engine::wire::WireFault;
use serde::{Deserialize, Serialize};

/// Wire replies retain the host's original fields. Typed replies stay owned.
#[derive(Clone, Serialize)]
#[serde(untagged)]
pub(in crate::run_engine::session::team_sessions) enum Reply {
    Wire(Box<RawValue>),
    Typed(LinkedAgentResult),
}

impl Reply {
    pub(super) fn typed(&self) -> Option<&LinkedAgentResult> {
        match self {
            Self::Typed(v) => Some(v),
            Self::Wire(_) => None,
        }
    }

    fn length(&self) -> Result<usize, Fault> {
        match self {
            Self::Wire(v) => Ok(crate::run_engine::wire::encoded_bytes(v.get())),
            Self::Typed(v) => Ok(serde_json::to_vec(v).map_err(WireFault::Output)?.len()),
        }
    }

    fn outcome(&self) -> Result<LinkedResult, Fault> {
        match self {
            Self::Wire(v) => Ok(serde_json::from_str(v.get()).map_err(WireFault::Input)?),
            Self::Typed(v) => Ok(LinkedResult {
                succeeded: v.succeeded,
                text: v.text.clone().into(),
                state: v.state.clone(),
            }),
        }
    }
}

impl From<Box<RawValue>> for Reply {
    fn from(value: Box<RawValue>) -> Self {
        Self::Wire(value)
    }
}

impl From<LinkedAgentResult> for Reply {
    fn from(value: LinkedAgentResult) -> Self {
        Self::Typed(value)
    }
}

pub(in crate::run_engine::session::team_sessions) struct Reservation {
    record: Record,
    framed_bytes: f64,
    result_limit: u32,
    local_message: Option<Message>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct LinkedInput<'a> {
    pub(in crate::run_engine::session::team_sessions) team_id: &'a str,
    pub(in crate::run_engine::session::team_sessions) message_id: &'a str,
    pub(in crate::run_engine::session::team_sessions) sender: &'a str,
    pub(in crate::run_engine::session::team_sessions) sender_agent_id: &'a str,
    pub(in crate::run_engine::session::team_sessions) content: &'a [ContentBlock],
}

#[derive(Deserialize)]
pub(in crate::run_engine::session::team_sessions) struct LinkedResult {
    #[serde(default)]
    pub(in crate::run_engine::session::team_sessions) succeeded: bool,
    #[serde(default)]
    pub(in crate::run_engine::session::team_sessions) text: serde_json::Value,
    pub(in crate::run_engine::session::team_sessions) state: Option<String>,
}

impl Reservation {
    pub(in crate::run_engine::session::team_sessions) fn input(&self) -> LinkedInput<'_> {
        let record = &self.record;
        LinkedInput {
            team_id: &record.team_id,
            message_id: &record.id,
            sender: &record.sender,
            sender_agent_id: &record.sender_agent_id,
            content: &record.content,
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn attached(&self) -> Option<(&Message, bool)> {
        self.local_message
            .as_ref()
            .map(|message| (message, self.record.delivery == Delivery::Wakeup))
    }

    fn reserved(&self) -> f64 {
        self.framed_bytes + f64::from(self.result_limit)
    }
}

/// Validated transport outcome still awaiting its caller's mailbox turn.
pub(in crate::run_engine::session::team_sessions) struct Confirmed(Reservation, u32);

impl Confirmed {
    pub(in crate::run_engine::session::team_sessions) fn record(&self) -> &Record {
        &self.0.record
    }
}

impl Mailbox {
    pub(in crate::run_engine::session::team_sessions) fn reserve_linked(
        &mut self,
        prepared: Prepared,
        result_limit: u32,
    ) -> Result<Reservation, Fault> {
        let lease = Reservation {
            record: prepared.record,
            framed_bytes: prepared.bytes,
            result_limit,
            local_message: None,
        };
        self.reserve(lease.reserved())?;
        Ok(lease)
    }

    pub(in crate::run_engine::session::team_sessions) fn reserve_attached(
        &mut self,
        prepared: Prepared,
    ) -> Result<Reservation, Fault> {
        let lease = Reservation {
            record: prepared.record,
            framed_bytes: prepared.bytes,
            result_limit: 0,
            local_message: Some(prepared.message),
        };
        self.reserve(lease.reserved())?;
        Ok(lease)
    }

    pub(in crate::run_engine::session::team_sessions) fn accept_attached(
        &mut self,
        lease: Reservation,
    ) -> Result<(&Record, bool), Fault> {
        self.budget.release(lease.reserved());
        let wakeup = lease
            .attached()
            .ok_or(Fault::Wire(WireFault::Run(crate::run_engine::Fault::CompletionKind)))?
            .1;
        self.budget.accept(lease.framed_bytes);
        self.records.push_back(lease.record);
        self.records
            .back()
            .map(|record| (record, wakeup))
            .ok_or(Fault::Wire(WireFault::Run(crate::run_engine::Fault::HostFailure)))
    }

    pub(in crate::run_engine::session::team_sessions) fn cancel_linked(&mut self, lease: Reservation) {
        self.budget.release(lease.reserved());
    }

    pub(in crate::run_engine::session::team_sessions) fn stage_linked(
        &mut self,
        mut lease: Reservation,
        result: impl Into<Reply>,
    ) -> Result<(Confirmed, LinkedResult), Fault> {
        let result = result.into();
        let checked = check_reply(&lease, &result);
        let (bytes, parsed) = checked.inspect_err(|_| self.budget.release(lease.reserved()))?;
        lease.record.result = Some(result);
        Ok((Confirmed(lease, bytes), parsed))
    }

    pub(in crate::run_engine::session::team_sessions) fn commit_linked(
        &mut self,
        Confirmed(lease, bytes): Confirmed,
    ) -> Result<&Record, Fault> {
        self.budget.release(lease.reserved());
        self.budget.accept(lease.framed_bytes + f64::from(bytes));
        self.records.push_back(lease.record);
        self.records
            .back()
            .ok_or(Fault::Wire(WireFault::Run(crate::run_engine::Fault::HostFailure)))
    }
}

fn check_reply(lease: &Reservation, result: &Reply) -> Result<(u32, LinkedResult), Fault> {
    let length = result.length()?;
    let bytes = u32::try_from(length).map_err(|_| Fault::LinkedResultLimit(lease.result_limit))?;
    if bytes > lease.result_limit {
        return Err(Fault::LinkedResultLimit(lease.result_limit));
    }
    Ok((bytes, result.outcome()?))
}

#[cfg(test)]
mod tests {
    use super::super::{Address, Delivery, Input, Mailbox, Record};
    use super::{Fault, RawValue};

    #[test]
    fn linked_reservations_cover_parallel_sends_and_release_on_rejection() -> Result<(), Box<dyn std::error::Error>> {
        let frame = || {
            Record::frame(
                ("team", "message".into(), "local".into(), "now"),
                (
                    Address {
                        name: "from",
                        agent: "from-id",
                    },
                    Address {
                        name: "to",
                        agent: "to-id",
                    },
                ),
                (Input::Text("fixture".into()), Delivery::Wakeup, 1_024),
            )
            .map_err(|error| format!("frame: {error:?}"))
        };
        let result = RawValue::from_string(r#"{"succeeded":true,"text":"done"}"#.into())?;
        let mut mailbox = Mailbox::new(1.0, 1_024.0, false);
        let lease = mailbox
            .reserve_linked(frame()?, 80)
            .map_err(|error| format!("reserve: {error:?}"))?;
        assert!(matches!(
            mailbox.reserve_linked(frame()?, 80),
            Err(Fault::MailboxLimit(..))
        ));
        mailbox.cancel_linked(lease);
        let small = mailbox
            .reserve_linked(frame()?, 1)
            .map_err(|error| format!("reserve: {error:?}"))?;
        assert!(matches!(
            mailbox.stage_linked(small, result.clone()),
            Err(Fault::LinkedResultLimit(1))
        ));
        let reserved = mailbox
            .reserve_linked(frame()?, 80)
            .map_err(|error| format!("reserve: {error:?}"))?;
        let (confirmed, parsed) = mailbox
            .stage_linked(reserved, result)
            .map_err(|error| format!("accept: {error:?}"))?;
        assert!(mailbox.records.is_empty());
        let record = mailbox
            .commit_linked(confirmed)
            .map_err(|error| format!("commit: {error:?}"))?;
        assert!(parsed.succeeded);
        assert_eq!(parsed.text, "done");
        assert!(serde_json::to_string(record)?.contains(r#""text":"done""#));
        assert!(matches!(
            mailbox.reserve_linked(frame()?, 80),
            Err(Fault::MailboxLimit(..))
        ));
        Ok(())
    }
}
