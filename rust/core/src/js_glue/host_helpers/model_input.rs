//! Model input projection: the runtime plans from modality facts whether images or documents must
//! be projected to text, or whether the request is rejected for the model.

use super::super::{Js, JsResult, callback::bind_callback};

/// `projectCallInput(withConfig, model)`.
pub(super) fn project<J: Js>(js: J, hooks: &J::Value, config: J::Value, model: J::Value) -> JsResult<J> {
    let mut effective = js.get_static(&config, "inputModalities")?;
    if js.nullish(&effective) {
        effective = js.get_static(&model, "inputModalities")?;
    }
    let plan = crate::model_limits::model_input_plan(|fact| input_fact(js, &config, &effective, fact))?;
    if let Some(fault) = plan.refusal() {
        let plan = js.number(f64::from(fault));
        let id = bind_callback(js, &model, move |[model, _, _]| js.get_static(&model, "id"))?;
        let rehydrate = bind_callback(js, hooks, move |[hooks, fault, _]| {
            js.construct(
                &js.get_static(&hooks, "ModelError")?,
                &[js.get_static(&fault, "message")?, js.get_static(&fault, "code")?],
            )
        })?;
        js.call_static(
            hooks,
            "modelRuntimePolicy",
            &[js.string("modelInputError"), plan, id, rehydrate],
        )?;
    }
    let (image, document) = plan.projection().unwrap_or_default();
    let projected = if image {
        with_messages(js, hooks, &config, "projectImagesForTextModel")?
    } else {
        config
    };
    if document {
        with_messages(js, hooks, &projected, "projectDocumentsForTextModel")
    } else {
        Ok(projected)
    }
}

/// `{ ...source, messages: project(source.messages) }`.
fn with_messages<J: Js>(js: J, hooks: &J::Value, source: &J::Value, project: &str) -> JsResult<J> {
    let copy = js.object()?;
    js.spread(&copy, source.clone())?;
    let messages = js.call(hooks, project, &[js.get_static(source, "messages")?])?;
    js.set_static(&copy, "messages", &messages)?;
    Ok(copy)
}

/// `undefined` 0, `'strict'` 1, `'project'` 2, anything else 3.
fn policy_fact<J: Js>(js: J, value: &J::Value) -> u32 {
    if js.is_undefined(value) {
        0
    } else if js.equal(value, &js.string("strict")) {
        1
    } else if js.equal(value, &js.string("project")) {
        2
    } else {
        3
    }
}

fn input_fact<J: Js>(
    js: J,
    config: &J::Value,
    effective: &J::Value,
    fact: crate::model_limits::ModelInputFact,
) -> JsResult<J, u32> {
    use crate::model_limits::ModelInputFact;
    let image = match fact {
        ModelInputFact::ImagePolicy => return Ok(policy_fact(js, &js.get_static(config, "imagePolicy")?)),
        ModelInputFact::DocumentPolicy => return Ok(policy_fact(js, &js.get_static(config, "documentPolicy")?)),
        ModelInputFact::UnsupportedImage => true,
        ModelInputFact::UnsupportedDocument => false,
    };
    if js.is_undefined(effective)
        || js.truthy(&js.call_static(
            effective,
            "includes",
            &[js.string(if image { "image" } else { "document" })],
        )?)
    {
        return Ok(0);
    }
    let has = super::super::message::modality_probe(js, image)?;
    let found = js.call_static(&js.get_static(config, "messages")?, "some", &[has])?;
    Ok(u32::from(js.truthy(&found)))
}
