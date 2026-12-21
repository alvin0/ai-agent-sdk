use super::{Js, JsResult, Type, session_config::hook};
use crate::js_glue::capability_data::{own_data, valid_object};

pub(in crate::js_glue) fn author<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let clone = js.text(&operation).as_deref() == Some("clone");
    let hooks = js.get(args, if clone { "3" } else { "2" })?;
    let source = valid_object(js, input.clone())?;
    let model = own_data(js, source, js.string("model"), false)?;
    let kind = match js.type_of(&model) {
        Type::Undefined => "missing",
        Type::String => "string",
        Type::Object if !js.is_array(&model)? => "object",
        _ => "invalid",
    };
    let runtime = crate::composition::author::runtime(kind).map_err(|message| js.error("TypeError", message))?;
    let method = match (clone, runtime) {
        (true, true) => "cloneRuntimeAgentDefinition",
        (true, false) => "cloneAdvancedAgent",
        (false, true) => "defineRuntimeAgentDefinition",
        (false, false) => "defineAdvancedAgent",
    };
    if clone {
        hook(js, &hooks, method, &[input, js.get(args, "2")?])
    } else {
        hook(js, &hooks, method, &[input])
    }
}
