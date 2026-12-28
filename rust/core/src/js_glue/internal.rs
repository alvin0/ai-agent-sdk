use super::{Js, JsResult, context_sections, embedding_validation, program_waits, provider, session, task_iterator};

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "sessionFlow" => session::flow::dispatch(js, args),
        "managedFlow" => session::managed::dispatch(js, args),
        "sessionOptions" => session::options::dispatch(js, args),
        "sessionRuntimeBinding" => session::binding::factory(js, js.get_static(args, "0")?),
        _ => other(js, method, args),
    }
}

// Do not compile optional section, embedding or provider code to open a session.
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn other<J: Js>(js: J, method: &str, args: &J::Value) -> JsResult<J> {
    match method {
        "contextSections" => context_sections::dispatch(js, args),
        "sessionSetup" => session::setup::dispatch(js, args),
        "embeddingValidation" => embedding_validation::dispatch(js, args),
        "programWaits" => program_waits::dispatch(js, args),
        "sessionRunOptions" => session::run_options::stream(js, args),
        "iterateRustTask" => task_iterator::open(js, args),
        "providerBridgeFactory" => provider::install::factory(js, args),
        _ => Err(js.error("TypeError", "Unknown Core JavaScript glue method")),
    }
}
