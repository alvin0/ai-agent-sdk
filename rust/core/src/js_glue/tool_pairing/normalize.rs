use super::{capture_row, handle, width};
use crate::js_glue::{Js, JsResult, iterable, session::freeze, sync_policy};
use serde_json::{Value, json};

pub(in crate::js_glue) fn normalize<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let messages = js.get_static(args, "0")?;
    let stored = js.truthy(&js.get_static(args, "1")?);
    let freeze_message = js.get_static(args, "2")?;
    let ids = js.new_instance("Map", &[])?;
    let result = if stored {
        normalize_stored(js, &messages, &ids, &freeze_message)?
    } else {
        Live::new(js, messages, ids, freeze_message).normalize()?
    };
    freeze(js, js.array(&result)?)
}

fn normalize_stored<J: Js>(
    js: J,
    messages: &J::Value,
    ids: &J::Value,
    freeze_message: &J::Value,
) -> JsResult<J, Vec<J::Value>> {
    let mut words = Vec::new();
    let mut row = 0_u32;
    while f64::from(row) < width(js, messages)? {
        capture_row(js, ids, (row, &js.get(messages, &row.to_string())?), &mut words)?;
        row += 1;
    }
    let plan =
        crate::memory::plan_history_tool_pairing(&words).map_err(|error| js.error("Error", &error.to_string()))?;
    let mut result = Vec::new();
    if plan.is_empty() {
        iterable::for_each(js, messages, |message| {
            result.push(message);
            Ok(())
        })?;
        return Ok(result);
    }
    let mut plan = plan.as_chunks::<2>().0.iter().peekable();
    for row in 0..row {
        if plan.peek().is_some_and(|pair| **pair == [row, u32::MAX]) {
            plan.next();
            continue;
        }
        let message = js.get(messages, &row.to_string())?;
        result.push(message.clone());
        while let Some(&[_, slot]) = plan.next_if(|pair| pair.first() == Some(&row)) {
            let block = js.get(&js.get_static(&message, "content")?, &slot.to_string())?;
            result.push(synthetic(js, freeze_message, &message, js.get_static(&block, "id")?)?);
        }
    }
    Ok(result)
}

struct Live<J: Js> {
    js: J,
    messages: J::Value,
    ids: J::Value,
    freeze: J::Value,
    iterator: Option<J::Value>,
    message: J::Value,
    blocks: J::Value,
    call: J::Value,
    result: Vec<J::Value>,
}

impl<J: Js> Live<J> {
    fn new(js: J, messages: J::Value, ids: J::Value, freeze: J::Value) -> Self {
        Self {
            js,
            messages,
            ids,
            freeze,
            iterator: None,
            message: js.undefined(),
            blocks: js.undefined(),
            call: js.undefined(),
            result: Vec::new(),
        }
    }

    fn normalize(mut self) -> JsResult<J, Vec<J::Value>> {
        sync_policy::agent(self.js, "historyPairing", &Value::Null, |effect, _| self.effect(effect))?;
        Ok(self.result)
    }

    fn effect(&mut self, effect: &str) -> JsResult<J, Value> {
        let js = self.js;
        match effect {
            "scan" => self.scan(),
            "next" => {
                if self.iterator.is_none() {
                    self.iterator = Some(iterator(js, &self.messages)?);
                }
                let iter = self
                    .iterator
                    .as_ref()
                    .ok_or_else(|| js.error("Error", "Missing history iterator"))?;
                let next = js.call_static(iter, "next", &[])?;
                if js.truthy(&js.get_static(&next, "done")?) {
                    return Ok(Value::Null);
                }
                self.message = js.get_static(&next, "value")?;
                let source = js.get_static(&self.message, "source")?;
                if js.equal(&js.get_static(&source, "kind")?, &js.string("tool")) {
                    let id = js.get_static(&js.get_static(&self.message, "source")?, "callId")?;
                    Ok(json!(handle(js, &self.ids, id)?))
                } else {
                    Ok(Value::Bool(false))
                }
            }
            "accept" => {
                self.result.push(self.message.clone());
                let assistant = js.equal(&js.get_static(&self.message, "role")?, &js.string("assistant"));
                if assistant {
                    self.blocks = iterator(js, &js.get_static(&self.message, "content")?)?;
                }
                Ok(Value::Bool(assistant))
            }
            "call" => loop {
                let next = js.call_static(&self.blocks, "next", &[])?;
                if js.truthy(&js.get_static(&next, "done")?) {
                    return Ok(Value::Null);
                }
                let block = js.get_static(&next, "value")?;
                if js.equal(&js.get_static(&block, "type")?, &js.string("tool-call")) {
                    self.call = js.get_static(&js.get_static(&next, "value")?, "id")?;
                    return Ok(json!(handle(js, &self.ids, self.call.clone())?));
                }
            },
            "interrupt" => {
                self.result
                    .push(synthetic(js, &self.freeze, &self.message, self.call.clone())?);
                Ok(Value::Null)
            }
            _ => Err(js.error("Error", "Unknown tool-pairing effect")),
        }
    }

    fn scan(&self) -> JsResult<J, Value> {
        let js = self.js;
        let mut facts = Vec::new();
        iterable::for_each(js, &self.messages, |message| {
            let content = js.get_static(&message, "content")?;
            iterable::for_each(js, &content, |block| self.scan_block(&mut facts, &block))
        })?;
        Ok(json!(facts))
    }

    fn scan_block(&self, facts: &mut Vec<u32>, block: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        for (code, kind, field) in [(0, "tool-call", "id"), (1, "tool-result", "toolCallId")] {
            if js.equal(&js.get_static(block, "type")?, &js.string(kind)) {
                facts.extend([code, handle(js, &self.ids, js.get_static(block, field)?)?]);
            }
        }
        Ok(())
    }
}

fn iterator<J: Js>(js: J, list: &J::Value) -> JsResult<J> {
    let symbol = js.get_static(&js.global_value("Symbol")?, "iterator")?;
    let method = js.call_static(&js.global_value("Reflect")?, "get", &[list.clone(), symbol])?;
    js.invoke(&method, list, &[])
}

fn synthetic<J: Js>(js: J, freeze_message: &J::Value, owner: &J::Value, call: J::Value) -> JsResult<J> {
    let text = js.record(&[
        ("type", js.string("text")),
        (
            "text",
            js.string("Error: the previous tool call was interrupted before a result was recorded"),
        ),
    ])?;
    let result = js.record(&[
        ("type", js.string("tool-result")),
        ("toolCallId", call.clone()),
        ("content", js.array(&[text])?),
        ("isError", js.boolean(true)),
    ])?;
    let id = js.call_static(
        &js.string("synthetic-tool-result:"),
        "concat",
        &[js.get_static(owner, "id")?, js.string(":"), call.clone()],
    )?;
    let source = js.record(&[("kind", js.string("tool")), ("callId", call)])?;
    let message = js.record(&[
        ("id", id),
        ("role", js.string("user")),
        ("source", source),
        ("content", js.array(&[result])?),
    ])?;
    js.invoke(freeze_message, &js.undefined(), &[message])
}
