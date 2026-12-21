use crate::io::{
    AbortSignal, Host,
    bridge::{BridgeTask, SyncEffects, callback_error},
};
use futures_util::future::{Either, select};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Deadline {
    timeout: u64,
    message: String,
    code: String,
}

impl Deadline {
    async fn apply(self, host: &impl Host, signal: &AbortSignal) -> Result<Value, Value> {
        let operation = std::pin::pin!(host.call("settle", Value::Null, signal));
        let timer = std::pin::pin!(host.sleep(self.timeout, signal));
        match select(operation, timer).await {
            Either::Left((result, _)) => result.map_err(callback_error),
            Either::Right((result, _)) => {
                result.map_err(callback_error)?;
                Err(json!({ "name": "AgentSdkError", "message": self.message, "code": self.code }))
            }
        }
    }
}

pub fn task(input: &str, effects: SyncEffects) -> serde_json::Result<BridgeTask> {
    let input: Deadline = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    Ok(BridgeTask::new(
        effects,
        move |host, signal| async move { input.apply(&host, &signal).await },
    )
    .with_js_utf16(false))
}
