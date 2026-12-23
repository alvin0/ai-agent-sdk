//! The public form of a message: provider replay state never leaves the runtime.

use super::{
    super::{Js, JsResult},
    hook,
};

/// A frozen copy of `message` without provider state in its source, blocks and annotations.
pub(in crate::js_glue) fn message<J: Js>(js: J, hooks: &J::Value, message: &J::Value) -> JsResult<J> {
    let mut source = js.get_static(message, "source")?;
    if js.equal(&js.get_static(&source, "kind")?, &js.string("model")) {
        source = js.record(&[
            ("kind", js.string("model")),
            ("provider", js.get_static(&source, "provider")?),
            ("model", js.get_static(&source, "model")?),
        ])?;
    }
    let result = js.object()?;
    js.spread(&result, message.clone())?;
    js.set_static(&result, "source", &source)?;
    js.set_static(&result, "content", &content(js, &js.get_static(message, "content")?)?)?;
    hook(js, hooks, "freezeMessage", &[result])
}

/// Copies of `blocks` without provider state, including nested content.
pub(super) fn content<J: Js>(js: J, blocks: &J::Value) -> JsResult<J> {
    let copy = js.function(move |[block, _, _]| public_block(js, &block))?;
    js.call_static(blocks, "map", &[copy])
}

fn public_block<J: Js>(js: J, block: &J::Value) -> JsResult<J> {
    let copy = without_state(js, block)?;
    match js.text(&js.get_static(&copy, "type")?).as_deref() {
        Some("text") => {
            let annotations = js.get_static(&copy, "annotations")?;
            if !js.is_undefined(&annotations) {
                let clean = js.function(move |[annotation, _, _]| without_state(js, &annotation))?;
                js.set_static(&copy, "annotations", &js.call_static(&annotations, "map", &[clean])?)?;
            }
        }
        Some("native-tool-call" | "tool-result") => {
            js.set_static(&copy, "content", &content(js, &js.get_static(&copy, "content")?)?)?;
        }
        _ => {}
    }
    Ok(copy)
}

fn without_state<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    let copy = js.object()?;
    js.copy_except(&copy, source, &["providerState"])?;
    Ok(copy)
}
