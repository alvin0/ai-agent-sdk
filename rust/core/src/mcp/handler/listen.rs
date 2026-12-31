//! Modern subscriptions for the fixed SDK catalog.
use super::{
    McpHandler, McpRequest, Method,
    web::{Answer, response},
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Default)]
pub(super) struct Listen {
    #[serde(rename = "_meta")]
    pub meta: Option<Value>,
    notifications: Option<Value>,
}

fn filter(value: &Value) -> bool {
    let Some(fields) = value.as_object() else {
        return false;
    };
    fields.iter().all(|(name, value)| match name.as_str() {
        "toolsListChanged" | "promptsListChanged" | "resourcesListChanged" => value.is_boolean(),
        "resourceSubscriptions" => value.as_array().is_some_and(|uris| uris.iter().all(Value::is_string)),
        _ => true,
    })
}

impl McpHandler {
    pub(super) fn listen(&self, request: &McpRequest) -> Option<Answer> {
        let Method::Listen { params } = &request.method else {
            return None;
        };
        let id = request.id.as_ref()?;
        let error = |code: i32, message: &str| {
            let body = json!({"jsonrpc":"2.0","error":{"code":code,"message":message},"id":id});
            Some(response(200, "application/json", body.to_string()))
        };
        // No ongoing subscriptions survive the acknowledgement for a static SDK catalog.
        if self.options.max_subscriptions == 0 {
            self.rejected("subscriptions/listen refused: subscription limit reached (0)".into());
            return error(-32603, "Subscription limit reached");
        }
        if !params.notifications.as_ref().is_some_and(filter) {
            return error(
                -32602,
                "Invalid params: 'notifications' is required and must be a valid SubscriptionFilter",
            );
        }
        let ack = json!({
            "jsonrpc":"2.0","method":"notifications/subscriptions/acknowledged",
            "params":{"notifications":{},"_meta":{"io.modelcontextprotocol/subscriptionId":id}},
        });
        let info = json!({"name":self.options.name,"version":self.options.version});
        let end = json!({"jsonrpc":"2.0","id":id,"result":{"resultType":"complete","_meta":{
            "io.modelcontextprotocol/subscriptionId":id,"io.modelcontextprotocol/serverInfo":info
        }}});
        let frames = format!("event: message\ndata: {ack}\n\nevent: message\ndata: {end}\n\n");
        Some(response(200, "text/event-stream", frames))
    }
}
