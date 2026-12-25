//! The route, effort and token limit of one session model call.
use super::{Js, JsResult};
use crate::{
    js_glue::{Type, executor_codec::effect_id},
    run_engine::call_config_projection,
};

const SAME_MODEL: u8 = 4;
const TOKENS: u8 = 3;

pub(in crate::js_glue) fn resolve<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [definition, runtime, invocation, binding] = js.read_slots(args, ["0", "1", "2", "3"])?;
    let base = if js.nullish(&runtime) { &definition } else { &runtime };
    let provider = js.get_static(base, "provider")?;
    let model = js.get_static(base, "model")?;
    let tokens = js.get_static(base, "maxTokens")?;
    let window = js.get_static(&definition, "contextWindow")?;
    let modalities = js.get_static(&definition, "inputModalities")?;
    let effort = if js.is_undefined(&runtime) {
        js.get_static(&definition, "effort")?
    } else {
        js.get_static(&runtime, "reasoningEffort")?
    };
    let target = js.opt_get_static(&invocation, "model")?;
    let requested = js.opt_get_static(&invocation, "maxTokens")?;
    let route = if js.nullish(&target) {
        None
    } else {
        Some([js.get_static(&target, "provider")?, js.get_static(&target, "model")?])
    };
    let request = if route.is_none() && js.nullish(&requested) {
        js.string("{}")
    } else {
        let route = route
            .as_ref()
            .map(|[provider, model]| js.record_static(&[("provider", provider.clone()), ("model", model.clone())]));
        js.stringify(js.record_static(&[
            ("route", route.transpose()?.unwrap_or_else(|| js.undefined())),
            ("maxTokens", js.boolean(!js.nullish(&requested))),
        ])?)?
    };
    let flags = projection(js, &binding, [&provider, &model, &request])?;
    let [provider, model] = match route {
        None => [provider, model],
        Some([target_provider, target_model]) => {
            let chosen = |value, fallback| if js.nullish(&value) { fallback } else { value };
            [chosen(target_provider, provider), chosen(target_model, model)]
        }
    };
    let result = js.record_static(&[("provider", provider), ("model", model)])?;
    let limit = match flags & TOKENS {
        1 => tokens,
        2 => requested,
        _ => js.undefined(),
    };
    let mut fields = Vec::with_capacity(4);
    if flags & SAME_MODEL != 0 && !js.nullish(&effort) {
        fields.push(("reasoningEffort", effort));
    }
    if !js.nullish(&limit) {
        fields.push(("maxTokens", limit));
    }
    fields.extend(
        [("contextWindow", window), ("inputModalities", modalities)]
            .into_iter()
            .filter(|(_, value)| !js.is_undefined(value)),
    );
    if !fields.is_empty() {
        js.extend(&result, &fields)?;
    }
    Ok(result)
}

fn projection<J: Js>(js: J, binding: &J::Value, [provider, model, request]: [&J::Value; 3]) -> JsResult<J, u8> {
    if [provider, model].iter().all(|value| js.type_of(value) == Type::String) {
        let text = |value| js.text(value).unwrap_or_default();
        return call_config_projection(&text(provider), &text(model), &text(request))
            .map_err(|fault| js.error("Error", &fault.to_string()));
    }
    // The installed binding reports its own conversion error for another type.
    let flags = js.call_static(
        binding,
        "callConfigProjection",
        &[provider.clone(), model.clone(), request.clone()],
    )?;
    Ok(u8::try_from(effect_id(js, &flags)?).unwrap_or_default())
}
