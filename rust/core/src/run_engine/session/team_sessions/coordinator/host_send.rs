//! Read a message that the host sends itself. The checks have the order in which
//! the host sees their errors, and a value of the wrong type has a `TypeError`.
use super::super::{
    JsonTeamSessions,
    mailbox::{Delivery, Input},
};
use super::{
    ManagedFault, MemberId,
    hosted_peers::PeerId,
    linked_transport::Request,
    local_mail::{message_to_itself, unknown_member},
};
use crate::{
    history::content::check_message_content,
    io::bridge::policy::Fault as TypeFault,
    model::ContentBlock,
    run_engine::{
        Fault,
        session::Stamp,
        wire::{WireFault, decode, encode},
    },
    team::validate_member_name,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The fields as the application wrote them.
#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    from: Value,
    #[serde(default)]
    target: Value,
    #[serde(default)]
    message: Value,
    #[serde(default)]
    delivery: Value,
    stamp: Stamp,
}

#[derive(Clone, Copy)]
pub(super) enum Address {
    Local(MemberId),
    Linked(PeerId),
}

pub(super) enum Refusal {
    /// The host throws this error for a value of the wrong type.
    Type(TypeFault),
    Other(ManagedFault),
}

impl From<TypeFault> for Refusal {
    fn from(fault: TypeFault) -> Self {
        Self::Type(fault)
    }
}

impl From<ManagedFault> for Refusal {
    fn from(fault: ManagedFault) -> Self {
        Self::Other(fault)
    }
}

impl From<WireFault> for Refusal {
    fn from(fault: WireFault) -> Self {
        Self::Other(fault.into())
    }
}

impl Refusal {
    pub(super) fn answer(self) -> Result<String, ManagedFault> {
        #[derive(Serialize)]
        struct Refused {
            fault: TypeFault,
        }
        match self {
            Self::Type(fault) => Ok(encode(&Refused { fault })?),
            Self::Other(fault) => Err(fault),
        }
    }
}

fn wrong(message: impl Into<String>) -> TypeFault {
    TypeFault::new("TypeError", message)
}

fn filled<'a>(value: &'a Value, label: &str) -> Result<&'a str, TypeFault> {
    value
        .as_str()
        .filter(|text| !crate::provider_http::policy::js_trim(text).is_empty())
        .ok_or_else(|| wrong(format!("{label} must be a non-empty string")))
}

fn name(value: &Value) -> Result<&str, TypeFault> {
    let name = filled(value, "A2A member name")?;
    validate_member_name(name, "A2A member name")?;
    Ok(name)
}

fn delivery(value: &Value) -> Result<Delivery, TypeFault> {
    match value {
        Value::Null => Ok(Delivery::Quiet),
        Value::String(kind) if kind == "quiet" => Ok(Delivery::Quiet),
        Value::String(kind) if kind == "wakeup" => Ok(Delivery::Wakeup),
        _ => Err(wrong("A2A delivery must be 'quiet' or 'wakeup'")),
    }
}

/// The path of an error names the entry that the message would have in the history.
fn content(value: Value, limit: u32, entry: u32) -> Result<Input, Refusal> {
    if usize::try_from(limit).is_ok_and(|limit| !value.is_null() && value.to_string().len() > limit) {
        return Err(wrong(format!("A2A message exceeds the {limit}-byte limit")).into());
    }
    match value {
        Value::Array(blocks) if !blocks.is_empty() => {
            let framed = [vec![json!({"type":"text","text":""})], blocks].concat();
            let framed = Value::Array(framed);
            check_message_content(&framed, &format!("history entry {entry} user.message.content"))?;
            let blocks = framed.as_array().into_iter().flatten().skip(1);
            let blocks = blocks.map(ContentBlock::deserialize).collect::<Result<_, _>>();
            Ok(Input::Blocks(blocks.map_err(WireFault::Input)?))
        }
        value @ Value::String(_) => Ok(Input::Text(filled(&value, "message")?.to_owned())),
        _ => Err(wrong("A2A message content must not be empty").into()),
    }
}

/// Another transport cannot put a message into a session without a run.
pub(in crate::run_engine::session::team_sessions) fn quiet_to_remote(target: &str) -> ManagedFault {
    ManagedFault::Argument {
        code: "TEAM_INVALID_MESSAGE",
        message: format!(
            "remote A2A member '{target}' cannot accept quiet injection; use followup_task or delivery 'wakeup'"
        ),
    }
}

impl super::super::resident::AgentMessage {
    fn wire(self) -> Result<Value, WireFault> {
        match self {
            Self::Text(text) => Ok(text.into()),
            Self::Blocks(blocks) => serde_json::to_value(blocks).map_err(|_| WireFault::Run(Fault::InvalidConfig)),
        }
    }
    pub(in crate::run_engine::session::team_sessions) fn checked(
        self,
        limit: u32,
        entry: u32,
    ) -> Result<Input, ManagedFault> {
        content(self.wire()?, limit, entry).map_err(Refusal::fault)
    }
}
impl Refusal {
    fn fault(self) -> ManagedFault {
        match self {
            Self::Other(fault) => fault,
            Self::Type(fault) => ManagedFault::Argument {
                code: "TEAM_INVALID_MESSAGE",
                message: fault.message,
            },
        }
    }
}

impl JsonTeamSessions {
    /// Read the request and find its participants.
    pub(super) fn host_request(&self, input: &str) -> Result<(Request, Address), Refusal> {
        self.check_message(decode(input)?)
    }

    fn check_message(&self, raw: Raw) -> Result<(Request, Address), Refusal> {
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let from = name(&raw.from)?;
        let sender = owner.host_message_sender(from)?;
        let target = name(&raw.target)?;
        let linked = owner.peers.hosted.lookup(target);
        let address = linked
            .map(Address::Linked)
            .or_else(|| owner.address(target).map(Address::Local))
            .ok_or_else(|| unknown_member(target))?;
        if from == target {
            return Err(message_to_itself().into());
        }
        let delivery = delivery(&raw.delivery)?;
        let entry = match address {
            Address::Local(member) => self.session(member)?.log.pending_sequence(0)?.value(),
            Address::Linked(peer) => {
                let remote = owner.peers.hosted.get(peer).is_some_and(|peer| peer.remote());
                if remote && delivery == Delivery::Quiet {
                    return Err(quiet_to_remote(target).into());
                }
                1
            }
        };
        let request = Request {
            sender,
            target: target.to_owned(),
            message: content(raw.message, owner.limits.message_bytes, entry)?,
            delivery,
            stamp: raw.stamp,
        };
        Ok((request, address))
    }
}

impl JsonTeamSessions {
    fn resident_request(
        &self,
        (from, target): (&str, &str),
        message: super::super::resident::AgentMessage,
        (delivery, stamp): (super::super::resident::Delivery, Stamp),
    ) -> Result<(Request, Address), ManagedFault> {
        use super::super::resident::Delivery;
        let delivery = match delivery {
            Delivery::Quiet => "quiet",
            Delivery::Wake => "wakeup",
        };
        let raw = Raw {
            from: from.into(),
            target: target.into(),
            delivery: delivery.into(),
            message: message.wire()?,
            stamp,
        };
        let (request, target) = self.check_message(raw).map_err(Refusal::fault)?;
        Ok((request, target))
    }

    pub(in crate::run_engine::session::team_sessions) fn reserve_remote(
        &mut self,
        (from, target): (&str, &str),
        message: super::super::resident::AgentMessage,
        (delivery, stamp): (super::super::resident::Delivery, Stamp),
    ) -> Result<super::super::resident::LinkedReservation, ManagedFault> {
        let (request, target) = self.resident_request((from, target), message, (delivery, stamp))?;
        let Address::Linked(peer) = target else {
            return Err(WireFault::Run(Fault::InvalidConfig).into());
        };
        self.0.coordinator()?.enqueue(request, peer)
    }

    pub(in crate::run_engine::session::team_sessions) fn resident_message(
        &mut self,
        (from, target): (&str, &str),
        message: super::super::resident::AgentMessage,
        (delivery, stamp): (super::super::resident::Delivery, Stamp),
    ) -> Result<(super::super::resident::SendAgentMessageResult, Vec<MemberId>), ManagedFault> {
        let (request, target) = self.resident_request((from, target), message, (delivery, stamp))?;
        let Address::Local(member) = target else {
            return Err(WireFault::Run(Fault::InvalidConfig).into());
        };
        let answer = self.commit_message(
            (request.sender, member),
            (request.message, request.delivery),
            &request.stamp,
        )?;
        Ok((answer.receipt.into(), answer.ready))
    }
}
