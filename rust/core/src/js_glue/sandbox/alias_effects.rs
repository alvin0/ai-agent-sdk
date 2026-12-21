use super::{Js, JsResult, aliases, js_json_utf16, promise, run_profile_task};
use crate::io::bridge::{BridgeTask, SyncEffects, callback_error};

pub(super) fn scan<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let prepare = || {
        let roots = js.get(args, "0")?;
        let options = js.get(args, "1")?;
        let roots = js.text(&js.stringify(roots)?).unwrap_or_default();
        let roots = serde_json::from_str(&js_json_utf16::encode(&roots))
            .map_err(|error| js.error("TypeError", &error.to_string()))?;
        let limits = aliases::Limits {
            max_entries: limit(js, &options, "maxEntries")?,
            max_depth: limit(js, &options, "maxDepth")?,
        };
        let sync = SyncEffects::from_dispatch(
            |_, _| Err("No sync scan effect".into()),
            |_| Err("No scan randomness".into()),
        );
        let task = BridgeTask::new(sync, |host, signal| async move {
            let result = aliases::scan(&host, &signal, roots, limits)
                .await
                .map_err(callback_error)?;
            serde_json::to_value(result).map_err(|error| serde_json::json!({ "message": error.to_string() }))
        })
        .with_js_utf16(true);
        run_profile_task(js, task, hooks)
    };
    prepare().or_else(|error| js.call(&js.global_value("Promise")?, "reject", &[js.caught(error)?]))
}

fn limit<J: Js>(js: J, options: &J::Value, key: &str) -> JsResult<J, Option<f64>> {
    let value = js.get(options, key)?;
    if js.nullish(&value) {
        return Ok(None);
    }
    Ok(js.numeric(&js.global_call("Number", &[value])?))
}

pub(super) fn dispatch<J: Js>(js: J, hooks: &J::Value, effect: &str, input: J::Value) -> JsResult<J> {
    if effect == "join" {
        return js.call(hooks, effect, &js.elements(&input)?);
    }
    let stat = js.call(hooks, effect, &[input]);
    promise(js, |scope| async move {
        let stat = scope.wait_result(stat).await?;
        js.record(&[
            ("link", js.call(&stat, "isSymbolicLink", &[])?),
            ("directory", js.call(&stat, "isDirectory", &[])?),
            ("file", js.call(&stat, "isFile", &[])?),
            ("nlink", js.get(&stat, "nlink")?),
        ])
    })
}
