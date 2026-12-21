use super::{Js, JsResult};
use crate::sandbox::node::seatbelt::{PROGRAM, ProfileCache};
use serde_json::{Value, json};
use std::{cell::RefCell, slice::from_ref};

pub(super) fn failure_rules(validated: bool) -> Value {
    let mut rules = Vec::new();
    if !validated {
        rules.push(json!({
            "allowedExitCodes": [65], "fatalSignatures": ["sandbox-exec:"], "excludedSignatures": ["execvp"],
        }));
    }
    rules.push(json!({ "fatalSignatures": ["sandbox_init", "sandbox_apply"] }));
    json!(rules)
}

pub(super) fn accepted<J: Js>(js: J, profile: J::Value, hooks: &J::Value) -> JsResult<J> {
    let mut check = js.get(hooks, "check")?;
    if js.is_undefined(&check) {
        let probe = js.get(hooks, "spawnSync")?;
        let cache = RefCell::new(ProfileCache::default());
        check = js.function(move |[profile, _, _]| {
            let key = js.text(&js.stringify(profile.clone())?).unwrap_or_default();
            if let Some(accepted) = cache.borrow().get(&key) {
                return Ok(js.boolean(accepted));
            }
            let units = js.get(&profile, "length")?;
            let units = js
                .numeric(&units)
                .unwrap_or_default()
                .to_string()
                .parse()
                .unwrap_or_default();
            let accepted = probe_profile(js, &probe, profile).unwrap_or(false);
            cache.borrow_mut().insert(key, units, accepted);
            Ok(js.boolean(accepted))
        })?;
        js.set(hooks, "check", &check)?;
    }
    js.invoke(&check, &js.undefined(), from_ref(&profile))
}

fn probe_profile<J: Js>(js: J, spawn: &J::Value, profile: J::Value) -> JsResult<J, bool> {
    let args = js.array(&[js.string("-p"), profile, js.string("true")])?;
    let options = js.record(&[
        ("timeout", js.number(5_000.0)),
        ("stdio", js.string("ignore")),
        ("windowsHide", js.boolean(true)),
    ])?;
    let result = js.invoke(spawn, &js.undefined(), &[js.string(PROGRAM), args, options])?;
    Ok(js.is_undefined(&js.get(&result, "error")?) && js.numeric(&js.get(&result, "status")?) == Some(0.0))
}
