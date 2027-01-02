use super::{Js, JsResult, Replay, number};
use crate::{
    js_glue::Type,
    memory::compaction_windows::is_count,
    run_engine::compaction_replay::{Description, Projection},
};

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
        && is_count(number(js, &max))
        && is_count(number(js, &js.get_static(&budget, "remaining")?));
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
    let source = if js
        .text(&js.get_static(&source, "kind")?)
        .is_some_and(|kind| Projection::strip_source(&kind))
    {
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
        let text = match Projection::for_block(kind.as_deref().unwrap_or_default()) {
            Projection::Text => get("text")?,
            Projection::Reasoning => return self.reasoning(&block),
            Projection::Image => describe(js, Description::Image(js.get_static(&get("source")?, "kind")?))?,
            Projection::Document => self.document(&block)?,
            Projection::Arguments => return self.arguments(&block).map(Some),
            Projection::Children => return self.children(&block).map(Some),
            Projection::Native => self.native(&block)?,
            Projection::Unsupported => describe(js, Description::Unsupported(safe_json(js, block)?))?,
        };
        self.text(text).map(Some)
    }

    fn reasoning(&mut self, block: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let value = js.get_static(block, "text")?;
        let empty = js.equal(&js.get_static(&value, "length")?, &js.number(0.0));
        let Some(text) = Projection::reasoning(empty, || js.get_static(block, "text")).transpose()? else {
            return Ok(None);
        };
        self.text(describe(js, Description::Reasoning(text))?).map(Some)
    }

    fn document(&self, block: &J::Value) -> JsResult<J> {
        let js = self.js;
        let name = js.get_static(block, "filename")?;
        let label = Projection::document((!js.nullish(&name)).then_some(Ok(name)), || {
            js.get_static(&js.get_static(block, "source")?, "kind")
        })?;
        describe(js, Description::Document(label))
    }

    fn arguments(&mut self, block: &J::Value) -> JsResult<J> {
        let js = self.js;
        let leaf = js.object()?;
        js.spread(&leaf, block.clone())?;
        let arguments = js.get_static(block, "arguments")?;
        js.set(&leaf, "arguments", &arguments)?;
        self.leaf(1.0, leaf, arguments)
    }

    fn children(&mut self, block: &J::Value) -> JsResult<J> {
        let js = self.js;
        let leaf = js.object()?;
        js.spread(&leaf, block.clone())?;
        let content = self.blocks(&js.get_static(block, "content")?)?;
        js.set(&leaf, "content", &content)?;
        Ok(leaf)
    }

    fn native(&self, block: &J::Value) -> JsResult<J> {
        let js = self.js;
        let name = js.get_static(block, "name")?;
        let status = js.get_static(block, "status")?;
        let status = (!js.nullish(&status)).then_some(status);
        let args = js.get_static(block, "arguments")?;
        let json = (!js.nullish(&args)).then(|| safe_json(js, args)).transpose()?;
        describe(js, Description::Native(name, status, json))
    }
}

fn describe<J: Js>(js: J, item: Description<J::Value>) -> JsResult<J> {
    let parts = item.parts(|part| js.string(part));
    js.call_static(&js.string(""), "concat", &parts)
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
