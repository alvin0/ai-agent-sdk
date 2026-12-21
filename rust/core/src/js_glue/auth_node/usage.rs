//! `--usage` for the Codex login CLI: fetch the account's remaining usage and print it.

use crate::js_glue::{Js, JsResult, promise::promise};

/// Resolves the CLI exit code once the rendered usage is written to stdout.
pub(super) fn report<J: Js>(js: J, hooks: &J::Value, [store, location, options]: [J::Value; 3]) -> JsResult<J> {
    let request = js.record(&[("authStore", store)])?;
    let options = if js.is_undefined(&options) {
        js.object()?
    } else {
        options
    };
    let issuer = js.get_static(&options, "issuer")?;
    if !js.is_undefined(&issuer) {
        js.set_static(&request, "oauth", &js.record(&[("issuer", issuer)])?)?;
    }
    let fetch = js.get_static(&options, "fetch")?;
    if !js.is_undefined(&fetch) {
        js.set_static(&request, "fetch", &fetch)?;
    }
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let usage = scope
            .wait_result(js.call(&hooks, "getCodexNodeUsage", &[request]))
            .await?;
        let text = js.call(&hooks, "renderUsage", &[usage, location])?;
        let stdout = js.get_static(&js.global_value("process")?, "stdout")?;
        js.call(&stdout, "write", &[text])?;
        Ok(js.number(0.0))
    })
}
