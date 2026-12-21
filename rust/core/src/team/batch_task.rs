use super::surface::{field, set};
use crate::io::{AbortSignal, Host, Value, bridge::callback_error};
use serde_json::json;

const NIL: Value = Value::Null;

pub async fn run(host: &impl Host, join: bool) -> Result<Value, Value> {
    let signal = AbortSignal::default();
    let call = async |name, payload| host.call(name, payload, &signal).await.map_err(callback_error);
    let execute = async {
        call("spawn", json!(join)).await?;
        if !join {
            call("notice", NIL).await?;
            let aborted = call("aborted", NIL).await? == true;
            let flags = if aborted { json!({"cancelled":true}) } else { json!({}) };
            return call("payload", json!({"flags":flags})).await;
        }
        let wait = async {
            let terminal = call("wait", NIL).await?;
            if call("pending", NIL).await? == true {
                call("notice", NIL).await?;
            }
            let mut flags = json!({"timed_out":field(&terminal,"timedOut")});
            if field(&terminal, "interrupted") == true {
                set(&mut flags, "interrupted", json!(true));
            }
            call("payload", json!({"flags":flags,"take":true})).await
        };
        match wait.await {
            Ok(value) => Ok(value),
            Err(error) => {
                call("rollback", NIL).await?;
                if call("aborted", NIL).await? != true {
                    return Err(error);
                }
                call("payload", json!({"flags":{"cancelled":true}})).await
            }
        }
    };
    let result = execute.await;
    call("close", NIL).await?;
    result
}
