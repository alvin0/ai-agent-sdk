use super::{Js, JsResult, Replay, number};
use crate::js_glue::Type;

pub(in crate::js_glue) fn sanitize<J: Js>(
    js: J,
    message: J::Value,
    (max, budget): (J::Value, J::Value),
    options: J::Value,
) -> JsResult<J> {
    let detached = js.call_static(&options, "isDetachedMessage", std::slice::from_ref(&message))?;
    let budgets = js.get_static(&options, "budgets")?;
    let batch = js.truthy(&detached)
        && js.truthy(&js.call_static(&budgets, "has", std::slice::from_ref(&budget))?)
        && is_budget(number(js, &max))
        && is_budget(number(js, &js.get_static(&budget, "remaining")?));
    let mut replay = Replay {
        js,
        max,
        budget,
        batch,
        leaves: Vec::new(),
    };
    let content = replay.blocks(&js.get_static(&message, "content")?)?;
    replay.finish()?;
    let source = js.get_static(&message, "source")?;
    let source = if js.equal(&js.get_static(&source, "kind")?, &js.string("model")) {
        js.record(&[
            ("kind", js.string("model")),
            (
                "provider",
                js.get_static(&js.get_static(&message, "source")?, "provider")?,
            ),
            ("model", js.get_static(&js.get_static(&message, "source")?, "model")?),
        ])?
    } else {
        js.get_static(&message, "source")?
    };
    let request = js.record(&[
        ("role", js.get_static(&message, "role")?),
        ("source", source),
        ("content", content),
    ])?;
    js.call_static(&options, "createMessage", &[request])
}

fn is_budget(value: f64) -> bool {
    (0.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0
}

impl<J: Js> Replay<J> {
    fn blocks(&mut self, content: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut result = Vec::new();
        let length = number(js, &js.get_static(content, "length")?);
        let mut index = 0_u32;
        while f64::from(index) < length {
            if let Some(block) = js.indexed(content, index)?
                && let Some(block) = self.block(block)?
            {
                result.push(block);
            }
            index += 1;
        }
        js.array(&result)
    }

    fn block(&mut self, block: J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let kind = js.text(&js.get_static(&block, "type")?);
        let get = |key| js.get_static(&block, key);
        let text = match kind.as_deref() {
            Some("text") => get("text")?,
            Some("reasoning") => {
                let value = get("text")?;
                if js.equal(&js.get_static(&value, "length")?, &js.number(0.0)) {
                    return Ok(None);
                }
                js.call_static(&js.string("[Reasoning summary] "), "concat", &[get("text")?])?
            }
            Some("image" | "document") => self.media(&block, kind.as_deref() == Some("image"))?,
            Some("tool-call") => {
                let leaf = js.object()?;
                js.spread(&leaf, block.clone())?;
                let arguments = js.get_static(&block, "arguments")?;
                js.set(&leaf, "arguments", &arguments)?;
                return self.leaf(1.0, leaf, arguments).map(Some);
            }
            Some("tool-result") => {
                let leaf = js.object()?;
                js.spread(&leaf, block.clone())?;
                let content = self.blocks(&get("content")?)?;
                js.set(&leaf, "content", &content)?;
                return Ok(Some(leaf));
            }
            Some("native-tool-call") => self.native(&block)?,
            _ => js.call_static(
                &js.string("[Unsupported content block: "),
                "concat",
                &[safe_json(js, block)?, js.string("]")],
            )?,
        };
        self.text(text).map(Some)
    }

    fn media(&self, block: &J::Value, image: bool) -> JsResult<J> {
        let js = self.js;
        let label = if image {
            js.undefined()
        } else {
            js.get_static(block, "filename")?
        };
        let label = if js.nullish(&label) {
            js.get_static(&js.get_static(block, "source")?, "kind")?
        } else {
            label
        };
        js.call_static(
            &js.string(if image { "[Image input: " } else { "[Document input: " }),
            "concat",
            &[label, js.string("]")],
        )
    }

    fn native(&self, block: &J::Value) -> JsResult<J> {
        let js = self.js;
        let name = js.get_static(block, "name")?;
        let status = js.get_static(block, "status")?;
        let status = if js.nullish(&status) {
            js.string("unknown")
        } else {
            status
        };
        let args = js.get_static(block, "arguments")?;
        let args = if js.nullish(&args) { js.object()? } else { args };
        js.call_static(
            &js.string("[Native tool "),
            "concat",
            &[name, js.string(" ("), status, js.string(")] "), safe_json(js, args)?],
        )
    }
}

fn safe_json<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    match js.call_static(&js.global_value("JSON")?, "stringify", std::slice::from_ref(&value)) {
        Ok(text) if js.type_of(&text) == Type::Undefined => Ok(js.string("")),
        Ok(text) => Ok(text),
        Err(error) => {
            js.caught(error)?;
            js.global_call("String", &[value])
        }
    }
}
