//! Reuse the previous result only if the exact callable and arguments still match.
use super::Key;
use crate::{
    model::{ContentBlock, ExtraFields},
    run_engine::{Fault, ToolCall, ToolId, ToolOutcome, ToolResult, wire},
};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, sync::Arc};

const PRIOR: &str = "duplicateOfCallId";

#[derive(Default)]
pub(super) struct Recovery {
    prior: Option<Arc<Prior>>,
    replanned: HashSet<Key>,
}

pub(super) struct Prior {
    tool: ToolId,
    raw: String,
    call_id: String,
    result: ToolResult,
}

/// Whether the run answered a call with the result of an earlier one.
pub(in crate::run_engine) fn is_reused(meta: Option<&Value>) -> bool {
    meta.is_some_and(|meta| meta.get("recovered") == Some(&Value::Bool(true)) && meta.get(PRIOR).is_some())
}

impl ToolResult {
    /// The source call for an identical successful repeat. Absent for a fresh execution.
    pub fn duplicate_of_call_id(&self) -> Option<&str> {
        let meta = self.meta.as_ref()?;
        if !is_reused(Some(meta)) {
            return None;
        }
        meta.get(PRIOR)?.as_str()
    }
}

impl Recovery {
    pub(super) fn record(&mut self, call: &ToolCall, tool: Option<ToolId>, result: &ToolResult) {
        let reusable = !result.is_error
            && result.additional_context.is_empty()
            && result.concludes_turn != Some(true)
            && !result
                .meta
                .as_ref()
                .is_some_and(|meta| meta.get("declined") == Some(&Value::Bool(true)));
        self.prior = tool.filter(|_| reusable).map(|tool| {
            Arc::new(Prior {
                tool,
                raw: call.raw_arguments.clone(),
                call_id: call.call_id.clone(),
                result: result.clone(),
            })
        });
    }

    pub(super) fn retained(&self) -> Option<Arc<Prior>> {
        self.prior.clone()
    }

    pub(super) fn replay(prior: Option<&Prior>, call: &ToolCall, tool: ToolId) -> Result<Option<ToolOutcome>, Fault> {
        let Some(prior) = prior.filter(|row| row.tool == tool && row.raw == call.raw_arguments) else {
            return Ok(None);
        };
        let detail = json!({
            "status": "duplicate_of",
            "callId": prior.call_id,
            "instruction": concat!(
                "This exact call already succeeded in this run. Use the retained result below; ",
                "do not call it again."
            ),
        });
        let text = wire::encode(&detail).map_err(|_| Fault::HostFailure)?;
        let mut content = Vec::with_capacity(prior.result.content.len() + 1);
        content.push(ContentBlock {
            kind: "text".to_owned(),
            fields: ExtraFields::from_iter([("text".into(), Value::String(text))]),
        });
        content.extend(prior.result.content.iter().cloned());
        let mut meta = match prior.result.meta.as_ref() {
            Some(Value::Object(meta)) => meta.clone(),
            _ => Map::new(),
        };
        meta.insert("recovered".into(), Value::Bool(true));
        meta.insert(PRIOR.into(), json!(prior.call_id));
        Ok(Some(ToolOutcome {
            content: Some(content),
            meta: Some(Value::Object(meta)),
            value: prior.result.value.clone(),
            ..ToolOutcome::default()
        }))
    }

    pub(super) fn first_replan(&mut self, keys: &[Key], only_recovered: bool) -> bool {
        if only_recovered && keys.iter().any(|key| self.replanned.contains(key)) {
            return false;
        }
        self.replanned.extend(keys.iter().cloned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Recovery, ToolCall, ToolId, ToolResult};
    use serde_json::json;

    #[test]
    fn matches_raw_arguments_and_registration_before_replaying() -> Result<(), Box<dyn std::error::Error>> {
        let mut recovery = Recovery::default();
        let mut call = ToolCall {
            call_id: "first".into(),
            tool_name: "read".into(),
            raw_arguments: "{}".into(),
        };
        let result: ToolResult = serde_json::from_value(json!({
            "content": [{"type":"text","text":"Saved."}],
            "value": "Saved.",
            "isError": false,
        }))?;
        recovery.record(&call, Some(ToolId(0)), &result);
        call.call_id = "duplicate".into();
        let recovered =
            Recovery::replay(recovery.prior.as_deref(), &call, ToolId(0))?.ok_or("missing retained result")?;
        assert_eq!(recovered.value, Some(json!("Saved.")));
        let meta = recovered.meta.ok_or("missing recovery metadata")?;
        assert_eq!(meta.get("duplicateOfCallId"), Some(&json!("first")));
        assert!(Recovery::replay(recovery.prior.as_deref(), &call, ToolId(1))?.is_none());
        call.raw_arguments = "{ }".into();
        assert!(Recovery::replay(recovery.prior.as_deref(), &call, ToolId(0))?.is_none());
        Ok(())
    }
}
