//! The session compactor: callbacks stay live across memory loads, model switches and resets.

use super::super::{Js, JsResult, callback::bind_callback};

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(hooks, name)?, &js.undefined(), args)
}

/// Resolve the policy before retaining any session callbacks.
pub(super) fn resolve<J: Js>(session: &super::Session<J>) -> JsResult<J> {
    let js = session.js;
    let option = session.option("compaction")?;
    let definition = js.get_static(&session.get("definition")?, "compaction")?;
    if js.equal(&option, &js.boolean(false)) {
        return Ok(option);
    }
    if js.is_undefined(&option) {
        return Ok(definition);
    }
    let option = if js.truthy(&option) { option } else { js.undefined() };
    session.hook("resolveCompactionConfig", &[option])
}

pub(super) fn create<J: Js>(js: J, hooks: &J::Value, input: J::Value, configured: J::Value) -> JsResult<J> {
    let pinned_state = js.record_static(&[("hooks", hooks.clone()), ("input", input.clone())])?;
    let pinned = bind_callback(js, &pinned_state, move |[state, _, _]| {
        let input = js.get_static(&state, "input")?;
        let memory = js.call_static(&input, "memory", &[])?;
        let limit = js.get_static(
            &js.get_static(&js.get_static(&input, "definition")?, "memory")?,
            "maxInjectedChars",
        )?;
        hook(
            js,
            &js.get_static(&state, "hooks")?,
            "renderRuntimeMemory",
            &[memory, limit],
        )
    })?;
    let options = js.record_static(&[
        (
            "registry",
            js.get_static(&js.get_static(&input, "options")?, "registry")?,
        ),
        ("config", js.get_static(&input, "config")?),
        ("history", js.get_static(&input, "history")?),
        ("system", js.get_static(&input, "system")?),
        ("pinnedMessages", pinned),
        ("tools", js.get_static(&input, "tools")?),
        ("policy", configured),
        ("lifecycle", js.get_static(&input, "lifecycle")?),
    ])?;
    js.construct(&js.get_static(hooks, "ContextCompactor")?, &[options])
}
