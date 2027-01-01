//! Keep accepted local team messages and their resource charges together.
use crate::{
    interop::{MailboxBudget, MailboxLimit},
    model::{ContentBlock, ExtraFields, Message},
    run_engine::wire::{WireFault, encode},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};

mod linked;
pub(super) use linked::{Confirmed, Reply};
pub(super) use linked::{LinkedInput, Reservation};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Delivery {
    #[default]
    Quiet,
    Wakeup,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Input {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

pub(super) struct Address<'a> {
    pub(super) name: &'a str,
    pub(super) agent: &'a str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    id: String,
    team_id: String,
    sender: String,
    sender_agent_id: String,
    target: String,
    target_agent_id: String,
    delivery: Delivery,
    content: Vec<ContentBlock>,
    status: &'static str,
    created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<linked::Reply>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct OwnedReceipt {
    message_id: String,
    status: &'static str,
    delivery: Delivery,
    target: String,
}

impl From<Delivery> for super::resident::Delivery {
    fn from(kind: Delivery) -> Self {
        match kind {
            Delivery::Quiet => Self::Quiet,
            Delivery::Wakeup => Self::Wake,
        }
    }
}

impl Record {
    pub(super) fn linked_receipt(&self) -> super::resident::SendAgentMessageResult {
        super::resident::SendAgentMessageResult {
            result: self.result.as_ref().and_then(linked::Reply::typed).cloned(),
            message_id: self.id.clone(),
            status: self.status,
            delivery: self.delivery.into(),
            target: self.target.clone(),
        }
    }
}

impl From<OwnedReceipt> for super::resident::SendAgentMessageResult {
    fn from(receipt: OwnedReceipt) -> Self {
        Self {
            result: None,
            message_id: receipt.message_id,
            status: receipt.status,
            delivery: receipt.delivery.into(),
            target: receipt.target,
        }
    }
}

pub(super) struct Prepared {
    pub(super) record: Record,
    pub(super) message: Message,
    bytes: f64,
}

pub(super) struct Staged {
    record: Record,
    bytes: f64,
    /// The message itself, while the sender of the host still has to pass it on.
    held: Option<Message>,
}

impl Staged {
    pub(super) fn record(&self) -> &Record {
        &self.record
    }

    pub(super) const fn held(&self) -> bool {
        self.held.is_some()
    }

    pub(super) fn take_message(&mut self) -> Option<Message> {
        self.held.take()
    }
}

impl Prepared {
    pub(super) fn receipt(&self) -> OwnedReceipt {
        self.record.owned_receipt()
    }

    pub(super) fn hold(self) -> Staged {
        Staged {
            record: self.record,
            bytes: self.bytes,
            held: Some(self.message),
        }
    }

    pub(super) fn stage<E>(self, inject: impl FnOnce(Message) -> Result<(), E>) -> Result<Staged, E> {
        inject(self.message)?;
        Ok(Staged {
            record: self.record,
            bytes: self.bytes,
            held: None,
        })
    }
}

#[derive(Debug)]
pub(super) enum Fault {
    Wire(WireFault),
    Empty,
    MessageLimit(u32),
    LinkedResultLimit(u32),
    MailboxLimit(MailboxLimit, f64),
}

impl From<WireFault> for Fault {
    fn from(error: WireFault) -> Self {
        Self::Wire(error)
    }
}

pub(super) struct Mailbox {
    budget: MailboxBudget,
    records: VecDeque<Record>,
}

impl Default for Mailbox {
    fn default() -> Self {
        use crate::team::defaults;
        Self::new(f64::from(defaults::MESSAGES), f64::from(defaults::MAILBOX_BYTES), true)
    }
}

impl Mailbox {
    pub(super) fn new(messages: f64, bytes: f64, evict_oldest: bool) -> Self {
        Self {
            budget: MailboxBudget::new(messages, bytes, evict_oldest),
            records: VecDeque::new(),
        }
    }

    pub(super) fn deliver<E>(
        &mut self,
        item: Prepared,
        inject: impl FnOnce(Message) -> Result<(), E>,
    ) -> Result<&Record, E>
    where
        E: From<Fault>,
    {
        self.reserve(item.bytes)?;
        let accepted = inject(item.message);
        if accepted.is_ok() {
            self.budget.accept(item.bytes);
            self.records.push_back(item.record);
        }
        self.budget.release(item.bytes);
        accepted?;
        self.records
            .back()
            .ok_or_else(|| E::from(Fault::Wire(WireFault::Run(crate::run_engine::Fault::HostFailure))))
    }

    pub(super) fn check_prepared(&self, item: &Prepared) -> Result<(), Fault> {
        self.budget
            .check_acceptances([item.bytes])
            .map_err(|error| Fault::MailboxLimit(error, self.budget.limit(error)))
    }

    pub(super) fn check_admission<'a>(&self, staged: impl IntoIterator<Item = &'a Staged>) -> Result<(), Fault> {
        self.budget
            .check_acceptances(staged.into_iter().map(|item| item.bytes))
            .map_err(|error| Fault::MailboxLimit(error, self.budget.limit(error)))
    }

    pub(super) fn begin(&mut self, item: Prepared) -> Result<Staged, Fault> {
        self.reserve(item.bytes)?;
        Ok(item.hold())
    }

    pub(super) fn release(&mut self, item: &Staged) {
        self.budget.release(item.bytes);
    }

    pub(super) fn publish(&mut self, item: Staged) -> Result<&Record, Fault> {
        self.reserve(item.bytes)?;
        self.release(&item);
        self.accept(item)
    }

    pub(super) fn accept(&mut self, item: Staged) -> Result<&Record, Fault> {
        self.budget.accept(item.bytes);
        self.records.push_back(item.record);
        self.records
            .back()
            .ok_or(Fault::Wire(WireFault::Run(crate::run_engine::Fault::HostFailure)))
    }

    fn reserve(&mut self, bytes: f64) -> Result<(), Fault> {
        let mut evicted = self
            .budget
            .reserve(bytes)
            .map_err(|error| Fault::MailboxLimit(error, self.budget.limit(error)))?;
        while evicted > 0.0 {
            self.records.pop_front();
            evicted -= 1.0;
        }
        Ok(())
    }

    pub(super) fn records(&self) -> Vec<super::resident::AgentMessageRecord> {
        self.records.iter().map(Into::into).collect()
    }

    pub(super) fn project(&self) -> Result<String, WireFault> {
        encode(&self.records)
    }
}

impl Record {
    pub(super) fn target(&self) -> &str {
        &self.target
    }

    pub(super) fn sender(&self) -> &str {
        &self.sender
    }

    pub(super) const fn delivery(&self) -> Delivery {
        self.delivery
    }

    pub(super) fn owned_receipt(&self) -> OwnedReceipt {
        OwnedReceipt {
            message_id: self.id.clone(),
            target: self.target.clone(),
            delivery: self.delivery,
            status: self.status,
        }
    }

    /// The sender, the target and the text that the sender wrote.
    pub(super) fn envelope(&self) -> [String; 3] {
        let text = self
            .content
            .iter()
            .skip(1)
            .filter_map(|block| block.fields.get("text")?.as_str());
        [self.sender.clone(), self.target.clone(), text.collect()]
    }

    pub(super) fn frame(
        (team, id, local_id, at): (&str, String, String, &str),
        (sender, target): (Address<'_>, Address<'_>),
        (input, delivery, limit): (Input, Delivery, u32),
    ) -> Result<Prepared, Fault> {
        let mut blocks = match input {
            Input::Text(text) if !crate::provider_http::policy::js_trim(&text).is_empty() => vec![text_block(text)],
            Input::Blocks(blocks) if !blocks.is_empty() => blocks,
            _ => return Err(Fault::Empty),
        };
        blocks.insert(0, text_block(format!("A2A message {id} from {}:", sender.name)));
        let framed_size = encode(&blocks)?.len();
        let bytes = u32::try_from(framed_size).map_err(|_| Fault::MessageLimit(limit))?;
        if bytes > limit {
            return Err(Fault::MessageLimit(limit));
        }
        let message = Message {
            role: "user".into(),
            content: blocks.clone(),
            extra: ExtraFields::from_iter([
                (
                    "source".into(),
                    json!({"kind":"agent-message","teamId":team,
                    "messageId":id,"sender":sender.name,"senderAgentId":sender.agent}),
                ),
                ("id".into(), json!(local_id)),
            ]),
        };
        Ok(Prepared {
            bytes: f64::from(bytes),
            message,
            record: Record {
                id,
                team_id: team.into(),
                sender: sender.name.into(),
                sender_agent_id: sender.agent.into(),
                target: target.name.into(),
                target_agent_id: target.agent.into(),
                delivery,
                content: blocks,
                status: "accepted",
                created_at: at.into(),
                result: None,
            },
        })
    }
}

fn text_block(text: String) -> ContentBlock {
    ContentBlock {
        kind: "text".into(),
        fields: ExtraFields::from_iter([("text".into(), json!(text))]),
    }
}

impl From<&Record> for super::resident::AgentMessageRecord {
    fn from(record: &Record) -> Self {
        Self {
            id: record.id.clone(),
            team_id: record.team_id.clone(),
            sender: record.sender.clone(),
            sender_agent_id: record.sender_agent_id.clone(),
            target: record.target.clone(),
            target_agent_id: record.target_agent_id.clone(),
            delivery: record.delivery.into(),
            content: record.content.clone(),
            status: record.status,
            created_at: record.created_at.clone(),
            result: record.result.as_ref().and_then(linked::Reply::typed).cloned(),
        }
    }
}
