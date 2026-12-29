use super::{Js, JsResult};

pub(super) fn start<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let mode = js
        .get_static(&at("1")?, "mode")
        .and_then(|mode| match js.text(&mode).as_deref() {
            Some("operational" | "reliable" | "audit") => Ok(mode),
            _ => Err(js.error("TypeError", "observation delivery mode is invalid")),
        });
    let (mode, error) = match mode {
        Ok(mode) => (mode, None),
        Err(e) => (js.string("operational"), Some(js.caught(e)?)),
    };
    let resource = at("2")?;
    let resource = if js.nullish(&resource) {
        js.record_static(&[
            ("sdkName", js.string("ai-agent-sdk")),
            ("sdkVersion", at("5")?),
            ("runtime", js.string("unknown")),
        ])?
    } else {
        resource
    };
    let observer = js.record_static(&[("mode", mode), ("resource", resource)])?;
    if let Some(error) = error {
        let failure = js.invoke(&at("6")?, &js.undefined(), &[error])?;
        js.extend(&observer, &[("failure", failure.clone())])?;
    }
    js.record_static(&[
        ("agentId", at("3")?),
        ("conversationId", at("4")?),
        ("observer", observer),
    ])
}
