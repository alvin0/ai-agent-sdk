use super::surface::field;
use super::surface::set;
use crate::io::{AbortSignal, Host, Value, bridge::callback_error};
use serde_json::json;

const NIL: Value = Value::Null;

pub async fn run(host: &impl Host, plan: &Value) -> Result<Value, Value> {
    let signal = AbortSignal::default();
    let call = async |name, payload| host.call(name, payload, &signal).await.map_err(callback_error);
    let run = async {
        if !field(plan, "previous").is_null() {
            call("previous", field(plan, "previous").clone()).await?;
        }
        if field(plan, "held") != true {
            call("original", NIL).await?;
        }
        if field(plan, "interrupt") == true {
            call("cancel", NIL).await?;
        }
        call("idle", NIL).await?;
        let response = call("dispatch", NIL).await?;
        call("publish", projection(&response)).await?;
        Ok::<_, Value>(())
    };
    let result = async {
        if let Err(error) = run.await
            && call("aborted", NIL).await? != true
        {
            let message = call("errorMessage", error).await?;
            call(
                "fail",
                json!({"status":"failed","error":message,"summary":message,
                "outcome":{"kind":"failed","message":message}}),
            )
            .await?;
        }
        Ok(())
    }
    .await;
    if field(plan, "held") == true {
        let facts = call("replacement", NIL).await?;
        let closed = field(&facts, "closing") == true;
        if field(&facts, "aborted") != true || closed {
            let status = if closed {
                json!("closed")
            } else if field(&facts, "pending") == true {
                json!("failed")
            } else {
                NIL
            };
            call("settle", status).await?;
            call("dependents", NIL).await?;
        }
    }
    call("release", field(plan, "id").clone()).await?;
    call("dependents", NIL).await?;
    call("activity", NIL).await?;
    result.map(|()| NIL)
}

fn projection(response: &Value) -> Value {
    let failure = response.get("failure").and_then(Value::as_str);
    let text = response
        .get("text")
        .unwrap_or(&Value::Null)
        .as_str()
        .unwrap_or_default();
    let target = &field(response, "worker");
    let mut outcome = if let Some(failure) = failure {
        let mut value = json!({"kind":"failed","message":failure});
        if !text.is_empty() {
            set(&mut value, "text", json!(text));
        }
        value
    } else {
        json!({"kind":"completed","text":text})
    };
    let mut result = json!({"worker":target,
            "agentId":field(response, "agentId"),
            "conversationId":field(response, "conversationId"),
            "text":text,"succeeded":failure.is_none()});
    if let Some(structured) = response.get("structured") {
        set(&mut outcome, "structured", structured.clone());
        set(&mut result, "structured", structured.clone());
    }
    json!({"result":result,"outcome":outcome,"error":failure,
            "status":if failure.is_some() {"failed"} else {"completed"},
            "summary":if text.is_empty() { failure.unwrap_or_default() } else { text }})
}
