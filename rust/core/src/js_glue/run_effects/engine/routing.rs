use super::{Js, JsResult};
use crate::run_engine::host_plan::{ModelRoute, Plan, Source, Sources};
use serde::{Deserialize, de::value};

pub(super) fn decide<J: Js>(js: J, [key, mask, _]: [J::Value; 3]) -> JsResult<J> {
    let plan = js
        .text(&key)
        .and_then(|name| Plan::deserialize(value::StrDeserializer::<value::Error>::new(&name)).ok());
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(&mask));
    let test = |mask: u32| bits & mask != 0;
    let sources = Sources {
        named: test(1),
        direct: test(2),
        adapter: test(4).then_some(test(8)),
        observed: test(16).then_some(test(32)),
        transport: test(64).then_some(test(128)),
    };
    Ok(js.number(match sources.next(plan) {
        Source::LookupAdapter => 1.0,
        Source::ReadContext => 2.0,
        Source::LookupTransport => 3.0,
        Source::Launch(ModelRoute::Registry) => 4.0,
        Source::Launch(ModelRoute::Adapter) => 5.0,
        Source::Launch(ModelRoute::Transport) => 6.0,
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
    let [active, current, registry, failed] = [1_u32, 2, 4, 8].map(|value| bits & value != 0);
    Ok(js.string(match End::decide(active, current, registry, failed) {
        End::Missing => "missing",
        End::Detached => "detached",
        End::Retain => "retain",
        End::Fail => "fail",
        End::Report => "report",
        End::Time => "time",
    }))
}
