use super::{Context, Js, JsResult};
use crate::{
    composition::tool_result_status,
    js_glue::{
        composition::session_config::{hook, set_defined},
        composition_helpers::public_message,
    },
};

impl<J: Js> Context<J> {
    pub(super) fn project(&self, event: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let kind = js.get_static(event, "type")?;
        let kind = js.text(&kind).unwrap_or_default();
        let result = match kind.as_str() {
            "span-start" | "span-end" => {
                return Ok(js
                    .truthy(&js.get_static(&self.options, "includeTraceEvents")?)
                    .then(|| event.clone()));
            }
            "text-delta" => self.text_delta(event)?,
            "assistant-message" => js.record(&[
                ("type", js.string("assistant-message")),
                (
                    "message",
                    public_message::message(js, &self.hooks, &js.get_static(event, "message")?)?,
                ),
            ])?,
            "assistant-replacement" => {
                let record = js.object()?;
                js.spread(&record, event.clone())?;
                let message = public_message::message(js, &self.hooks, &js.get_static(event, "message")?)?;
                js.set(&record, "message", &message)?;
                record
            }
            "text-end" | "reasoning-delta" => self.block_event(event, "index")?,
            "image-delta" => self.block_event(event, "itemId")?,
            "hook-system-message" => self.without(event, "runId")?,
            "compaction-start"
            | "compaction-end"
            | "turn-start"
            | "step-start"
            | "step-end"
            | "assistant-text"
            | "assistant-reasoning" => self.without(event, "trace")?,
            "assistant-native-tool" => hook(
                js,
                &self.hooks,
                "projectNativeToolEvent",
                &[
                    js.get_static(event, "call")?,
                    js.get_static(&self.options, "nativeProvider")?,
                ],
            )?,
            "tool-call" | "tool-result" => self.tool(event, &kind)?,
            _ => return self.interaction(event, &kind),
        };
        Ok(Some(result))
    }

    fn interaction(&self, event: &J::Value, kind: &str) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let result = match kind {
            "usage-progress" => {
                let result = js.record(&[("type", js.string(kind)), ("usage", js.get_static(event, "usage")?)])?;
                set_defined(js, &result, "attemptId", js.get_static(event, "attemptId")?)?;
                result
            }
            "approval-request" | "user-input-request" => {
                js.record(&[("type", js.string(kind)), ("request", js.get_static(event, "request")?)])?
            }
            "user-input-response" => js.record(&[
                ("type", js.string(kind)),
                (
                    "requestId",
                    js.get_static(&js.get_static(event, "request")?, "requestId")?,
                ),
                ("response", js.get_static(event, "response")?),
            ])?,
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    fn without(&self, event: &J::Value, field: &str) -> JsResult<J> {
        let output = self.js.object()?;
        self.js.copy_except(&output, event, &[field])?;
        Ok(output)
    }

    fn block_event(&self, event: &J::Value, key: &'static str) -> JsResult<J> {
        let js = self.js;
        let trace = js.get_static(event, "trace")?;
        let content = self.without(event, "trace")?;
        js.set(&content, "blockId", &self.block_id(&trace, js.get_static(event, key)?)?)?;
        Ok(content)
    }

    fn block_id(&self, trace: &J::Value, index: J::Value) -> JsResult<J> {
        let js = self.js;
        js.call(
            &js.string(""),
            "concat",
            &[js.get_static(trace, "spanId")?, js.string(":"), index],
        )
    }

    fn text_delta(&self, event: &J::Value) -> JsResult<J> {
        let js = self.js;
        let phase = js.get_static(event, "phase")?;
        let kind = if js.equal(&phase, &js.string("commentary")) {
            "commentary-delta"
        } else {
            "assistant-delta"
        };
        js.record(&[
            ("type", js.string(kind)),
            ("text", js.get_static(event, "text")?),
            ("index", js.get_static(event, "index")?),
            ("phase", js.get_static(event, "phase")?),
            (
                "blockId",
                self.block_id(&js.get_static(event, "trace")?, js.get_static(event, "index")?)?,
            ),
        ])
    }

    fn tool(&self, event: &J::Value, kind: &str) -> JsResult<J> {
        let js = self.js;
        let call_id = js.get_static(&js.get_static(event, "call")?, "callId")?;
        let name = js.get_static(&js.get_static(event, "call")?, "toolName")?;
        let record = js.record(&[("type", js.string(kind)), ("callId", call_id), ("name", name)])?;
        if kind == "tool-call" {
            let raw = js.get_static(&js.get_static(event, "call")?, "rawArguments")?;
            let value = match js.parse(raw.clone()) {
                Ok(value) => value,
                Err(error) => {
                    let _ = js.caught(error);
                    raw
                }
            };
            js.define(&record, "input", &value)?;
        } else {
            let result = js.get_static(event, "result")?;
            let is_error = js.truthy(&js.get_static(&result, "isError")?);
            let (declined, code) = if is_error {
                (
                    false,
                    js.text(&js.get_static(&js.get_static(&result, "error")?, "code")?),
                )
            } else {
                (
                    js.equal(
                        &js.opt_get_static(&js.get_static(&result, "meta")?, "declined")?,
                        &js.boolean(true),
                    ),
                    None,
                )
            };
            js.define(
                &record,
                "status",
                &js.string(tool_result_status(is_error, declined, code.as_deref())),
            )?;
            js.define(&record, "output", &js.get_static(event, "result")?)?;
        }
        Ok(record)
    }
}
