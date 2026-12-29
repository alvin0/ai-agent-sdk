use super::{Js, JsResult};
use crate::run_engine::host_plan::{ModelRoute, Plan, Source, Sources};
use serde::{Deserialize, de::value};

pub(in crate::js_glue::run_effects) fn probe<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(&js.get_static(args, "1")?));
    let mask = u8::try_from(bits).map_err(|_| js.error("Error", "Invalid adapter probe domain"))?;
    let grants: Vec<_> = (0..=u32::from(mask))
        .map(crate::run_engine::host_plan::binding::adapter_probe)
        .collect();
    let packet = serde_json::to_string(&grants).map_err(|_| js.error("Error", "Invalid adapter grants"))?;
    js.parse(js.string(&packet))
}

pub(in crate::js_glue::run_effects) fn decide<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [key, mask] = js.read_slots(args, ["1", "2"])?;
    let plan = js
        .text(&key)
        .and_then(|name| Plan::deserialize(value::StrDeserializer::<value::Error>::new(&name)).ok());
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(&mask));
    use crate::run_engine::host_plan::codes::{ModelRouteCode, ModelSourceFacts};
    let f = ModelSourceFacts::from_bits(bits);
    let sources = Sources {
        named: f.named,
        direct: f.direct,
        adapter: f.checked_adapter.then_some(f.adapter),
        observed: f.checked_context.then_some(f.observed),
        transport: f.checked_transport.then_some(f.transport),
    };
    Ok(js.number(match sources.next(plan) {
        Source::LookupAdapter => ModelRouteCode::LOOKUP_ADAPTER,
        Source::ReadContext => ModelRouteCode::READ_CONTEXT,
        Source::LookupTransport => ModelRouteCode::LOOKUP_TRANSPORT,
        Source::Launch(ModelRoute::Registry) => ModelRouteCode::REGISTRY,
        Source::Launch(ModelRoute::Adapter) => ModelRouteCode::ADAPTER,
        Source::Launch(ModelRoute::Transport) => ModelRouteCode::TRANSPORT,
    }))
}

pub(in crate::js_glue::run_effects) fn accounting<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [required, missing] = js.read_slots(args, ["1", "2"])?;
    let value = crate::run_engine::host_plan::read::accounting(js.truthy(&required), js.truthy(&missing));
    Ok(value.map_or_else(|| js.undefined(), |label| js.string(label)))
}

pub(in crate::js_glue::run_effects) fn ending<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    use crate::run_engine::host_plan::read::End;
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(&js.get_static(args, "1")?));
    let f = crate::run_engine::host_plan::codes::ReadFacts::from_bits(bits);
    Ok(js.string(match End::decide(f.active, f.current, f.registry, f.failed) {
        End::Missing => "missing",
        End::Detached => "detached",
        End::Retain => "retain",
        End::Fail => "fail",
        End::Report => "report",
        End::Time => "time",
    }))
}
