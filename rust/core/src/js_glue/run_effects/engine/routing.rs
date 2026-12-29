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
