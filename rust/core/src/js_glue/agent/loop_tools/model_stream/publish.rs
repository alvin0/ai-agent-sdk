use super::{Js, JsResult, Tools, overlay};
use crate::js_glue::Type;

impl<J: Js> Tools<J> {
    pub(super) fn publish_chunk(&self, chunk: J::Value) -> JsResult<J> {
        let js = self.js;
        let context = self.get("context")?;
        let emit = js.get_static(&context, "emit")?;
        let trace = js.get_static(&context, "trace")?;
        let phase = js.get_static(&context, "phase")?;
        let is_type = |kind| -> JsResult<J, bool> { Ok(js.equal(&js.get_static(&chunk, "type")?, &js.string(kind))) };
        let event = if is_type("text-delta")? {
            self.text_event(&chunk, phase, trace)?
        } else if is_type("reasoning-delta")? {
            self.reasoning_event(&chunk, trace)?
        } else if is_type("image-delta")? {
            self.image_event(&chunk, trace)?
        } else if is_type("usage")? {
            js.record_static(&[
                ("type", js.string("usage")),
                ("usage", js.get_static(&chunk, "usage")?),
                ("trace", trace),
            ])?
        } else if is_type("usage-progress")? {
            overlay(js, chunk, &[("trace", trace)])?
        } else {
            return Ok(js.undefined());
        };
        js.invoke(&emit, &js.undefined(), &[event])
    }

    fn text_event(&self, chunk: &J::Value, phase: J::Value, trace: J::Value) -> JsResult<J> {
        let js = self.js;
        let index = js.get_static(chunk, "index")?;
        let text = js.get_static(chunk, "text")?;
        let phase = if js.equal(&phase, &js.string("process")) {
            js.string("commentary")
        } else {
            let phase = js.get_static(chunk, "phase")?;
            if js.nullish(&phase) {
                js.string("unknown")
            } else {
                phase
            }
        };
        let seal = js.type_of(&index) == Type::Number
            && js.type_of(&text) == Type::String
            && js.type_of(&phase) == Type::String
            && js.truthy(&self.hook("isDetachedPlainSnapshot", std::slice::from_ref(&trace))?);
        let event = js.record_static(&[
            ("type", js.string("text-delta")),
            ("index", index),
            ("text", text),
            ("phase", phase),
            ("trace", trace),
        ])?;
        if seal {
            self.hook("sealDetachedPlainSnapshot", std::slice::from_ref(&event))?;
        }
        Ok(event)
    }

    fn reasoning_event(&self, chunk: &J::Value, trace: J::Value) -> JsResult<J> {
        let js = self.js;
        let index = js.get_static(chunk, "index")?;
        let text = js.get_static(chunk, "text")?;
        let kind = js.get_static(chunk, "kind")?;
        let kind = if js.nullish(&kind) { js.string("unknown") } else { kind };
        js.record_static(&[
            ("type", js.string("reasoning-delta")),
            ("index", index),
            ("text", text),
            ("reasoningKind", kind),
            ("trace", trace),
        ])
    }

    fn image_event(&self, chunk: &J::Value, trace: J::Value) -> JsResult<J> {
        let js = self.js;
        let event = js.record_static(&[
            ("type", js.string("image-delta")),
            ("itemId", js.get_static(chunk, "itemId")?),
            ("data", js.get_static(chunk, "data")?),
            ("mediaType", js.get_static(chunk, "mediaType")?),
        ])?;
        self.copy_defined(&event, chunk, &["partialIndex"])?;
        js.set_static(&event, "trace", &trace)?;
        Ok(event)
    }
}
