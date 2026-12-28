//! The linked transport owns I/O and returns only one completion to the mailbox.
use super::{ContentBlock, Delivery, Fault, Mailbox, Message, Prepared, RawValue, Record};
use crate::run_engine::wire::WireFault;
use serde::{Deserialize, Serialize};

pub(in crate::run_engine::session::team_sessions) struct Reservation {
    record: Record,
    framed_bytes: f64,
    result_limit: u32,
    local_message: Option<Message>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct LinkedInput<'a> {
    team_id: &'a str,
    message_id: &'a str,
    sender: &'a str,
    sender_agent_id: &'a str,
    content: &'a [ContentBlock],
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

    pub(in crate::run_engine::session::team_sessions) fn accept_linked(
        &mut self,
        mut lease: Reservation,
        result: Box<RawValue>,
    ) -> Result<(&Record, LinkedResult), Fault> {
        self.budget.release(lease.reserved());
        let length = crate::run_engine::wire::encoded_bytes(result.get());
        let bytes = u32::try_from(length).map_err(|_| Fault::LinkedResultLimit(lease.result_limit))?;
        if bytes > lease.result_limit {
            return Err(Fault::LinkedResultLimit(lease.result_limit));
        }
        let parsed = serde_json::from_str(result.get()).map_err(WireFault::Input)?;
        lease.record.result = Some(result);
        self.budget.accept(lease.framed_bytes + f64::from(bytes));
        self.records.push_back(lease.record);
        self.records
            .back()
            .map(|record| (record, parsed))
            .ok_or(Fault::Wire(WireFault::Run(crate::run_engine::Fault::HostFailure)))
    }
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
            mailbox.accept_linked(small, result.clone()),
            Err(Fault::LinkedResultLimit(1))
        ));
        let reserved = mailbox
            .reserve_linked(frame()?, 80)
            .map_err(|error| format!("reserve: {error:?}"))?;
        let (record, parsed) = mailbox
            .accept_linked(reserved, result)
            .map_err(|error| format!("accept: {error:?}"))?;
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
