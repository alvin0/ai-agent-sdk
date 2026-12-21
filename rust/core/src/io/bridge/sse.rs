use super::{BridgeTask, SyncEffects};
use crate::{
    http::{SseError, open_sse},
    io::{HostError, HttpRequest},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct RequestHead {
    method: String,
    url: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
}

pub fn sse_collect(
    request: &str,
    limits: &str,
    body: Option<Vec<u8>>,
    sync: SyncEffects,
) -> serde_json::Result<BridgeTask> {
    let RequestHead { method, url, headers } = serde_json::from_str(request)?;
    let request = HttpRequest {
        method,
        url,
        headers,
        body,
    };
    let limits = serde_json::from_str(limits)?;
    Ok(BridgeTask::new(sync, |host, signal| async move {
        let result = async {
            let mut stream = open_sse(&host, request, limits, &signal).await?;
            while let Some(event) = stream.next_event().await? {
                host.emit(json!(event), &signal).await?;
            }
            Ok::<_, SseError>(Value::Null)
        }
        .await;
        result.map_err(sse_error_json)
    }))
}

fn sse_error_json(error: SseError) -> Value {
    let mut value = json!({ "code": error.code, "message": error.message, "status": error.status });
    if let Some(HostError::Aborted(cause) | HostError::Callback(cause) | HostError::Network(cause)) = error.host_error
        && let Some(fields) = value.as_object_mut()
    {
        fields.insert("cause".into(), cause);
    }
    value
}
