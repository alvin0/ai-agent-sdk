//! Freeze the public objects. Both read-only roles retain the caller's tool order and object identities.
use super::super::{Js, JsResult};
use crate::run_engine::resident::{SpawnContext, managed_agent_role_presets};

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Object")?, "freeze", &[value])
}

/// Construct the role list with a single frozen copy of readOnlyTools.
pub(super) fn presets<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let listed = js.get_static(options, "readOnlyTools")?;
    let listed = if js.nullish(&listed) { js.array(&[])? } else { listed };
    let tools = freeze(js, js.call_static(&js.global_value("Array")?, "from", &[listed])?)?;
    let mut roles = Vec::new();
    for role in managed_agent_role_presets(std::iter::empty::<String>()) {
        let mut fields = vec![
            ("name", js.string(&role.name)),
            ("description", js.string(&role.description)),
        ];
        if let Some(when) = role.when_to_use {
            fields.push(("whenToUse", js.string(&when)));
        }
        if let Some(instructions) = role.instructions {
            fields.push(("instructions", js.string(&instructions)));
        }
        if role.tools.is_some() {
            fields.push(("tools", tools.clone()));
        }
        if let Some(context) = role.context {
            let key = match context {
                SpawnContext::Fresh => "fresh",
                SpawnContext::Fork => "fork",
            };
            fields.push(("context", js.string(key)));
        }
        roles.push(freeze(js, js.record_static(&fields)?)?);
    }
    freeze(js, js.array(&roles)?)
}
