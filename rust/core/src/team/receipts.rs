use crate::{interop::TeamReceiptLedger, js_json_utf16};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Default)]
pub struct Receipts(TeamReceiptLedger<str>);

#[derive(Deserialize)]
struct Command<'a> {
    op: &'a str,
    #[serde(default)]
    recipient: String,
    #[serde(default)]
    worker: String,
    id: Option<f64>,
}

impl Receipts {
    pub fn apply(&mut self, input: &str) -> serde_json::Result<String> {
        let input = js_json_utf16::encode(input);
        let Command {
            op,
            recipient,
            worker,
            id,
        } = serde_json::from_str(&input)?;
        let value = match op {
            "claim" => json!(id.is_some_and(|id| self.0.claim(&recipient, &worker, id))),
            "isClaimed" => json!(id.is_some_and(|id| self.0.is_claimed(&recipient, &worker, id))),
            "release" => json!(id.is_some_and(|id| self.0.release(&recipient, &worker, id))),
            "recipientCount" => json!(self.0.recipient_count()),
            "forgetRecipient" => {
                self.0.forget_recipient(&recipient);
                Value::Null
            }
            "forgetWorker" => {
                self.0.forget_worker(&worker);
                Value::Null
            }
            "clear" => {
                self.0.clear();
                Value::Null
            }
            _ => Value::Null,
        };
        serde_json::to_string(&value)
    }
}
