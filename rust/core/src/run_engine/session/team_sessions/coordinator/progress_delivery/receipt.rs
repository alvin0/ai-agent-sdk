use super::{RunFault, Stamp, Stop, Ticket, Value, WireFault};
use serde::Deserialize;

// Keep the clock in the direct serde JSON envelope, outside tagged buffering.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Receipt {
    arguments: Option<Value>,
    kind: ReceiptKind,
    ticket: Option<Ticket>,
    delivered: Option<bool>,
    threw: Option<Vec<bool>>,
    reason: Option<HostStop>,
    stamp: Stamp,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ReceiptKind {
    Timer,
    Delivered,
    Observed,
    Parse,
    Configure,
    Stop,
}

pub(super) enum Command {
    Parse(Value),
    Configure(Value),
    Timer(Ticket),
    Delivered(Ticket, bool),
    StopObserved,
    Stop(HostStop),
}

impl Receipt {
    pub(super) fn checked(self) -> Result<(Command, Stamp), WireFault> {
        if let Some(threw) = self.threw {
            if !matches!(self.kind, ReceiptKind::Observed)
                || self.delivered.is_some()
                || self.arguments.is_some()
                || self.reason.is_some()
            {
                return Err(WireFault::Run(RunFault::CompletionKind));
            }
            // Stop notifications cannot restart the schedule. Live delivery
            // requires every callback to have returned normally.
            let command = self.ticket.map_or(Command::StopObserved, |ticket| {
                Command::Delivered(ticket, !threw.contains(&true))
            });
            return Ok((command, self.stamp));
        }
        let command = match (self.kind, self.ticket, self.delivered, self.reason, self.arguments) {
            (ReceiptKind::Parse, None, None, None, value) => {
                Command::Parse(value.unwrap_or_else(|| Value::Object(Default::default())))
            }
            (ReceiptKind::Configure, None, None, None, value) => {
                Command::Configure(value.unwrap_or_else(|| Value::Object(Default::default())))
            }
            (ReceiptKind::Timer, Some(ticket), None, None, None) => Command::Timer(ticket),
            (ReceiptKind::Delivered, Some(ticket), Some(delivered), None, None) => {
                Command::Delivered(ticket, delivered)
            }
            (ReceiptKind::Stop, None, None, Some(reason), None) => Command::Stop(reason),
            _ => return Err(WireFault::Run(RunFault::CompletionKind)),
        };
        Ok((command, self.stamp))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum HostStop {
    Host,
    RunEnded,
    Aborted,
    Closed,
    Steered,
}

impl From<HostStop> for Stop {
    fn from(stop: HostStop) -> Self {
        match stop {
            HostStop::Host => Self::Host,
            HostStop::RunEnded => Self::RunEnded,
            HostStop::Aborted => Self::Aborted,
            HostStop::Closed => Self::Closed,
            HostStop::Steered => Self::Steered,
        }
    }
}
