use super::{
    Js, JsResult, adapter_defaults, bus_helpers, capability, message, privacy, resources, retry_policy, usage,
};

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "adapterDefaults" => adapter_defaults::dispatch(js, args),
        "messageLeaf" => message::dispatch(js, args),
        "busHelpers" => bus_helpers::dispatch(js, args),
        "capabilityOperation" => capability::dispatch(js, args),
        "observationPrivacy" => privacy::dispatch(js, args),
        "runtimeResources" => resources::dispatch(js, args),
        "retryPolicy" => retry_policy::dispatch(js, args),
        "observationUsage" => usage::dispatch(js, args),
        _ => Err(js.error("TypeError", "Unknown Core JavaScript glue method")),
    }
}
