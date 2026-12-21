//! The `codex_generate_image` tool definition; `defineTool` stays on the TypeScript side.

use crate::js_glue::{Js, JsResult, Type, callback::bind_callback, promise::promise};

const PARAMETERS: &str = concat!(
    r#"{"type":"object","properties":{"prompt":{"type":"string","minLength":1}},"#,
    r#""required":["prompt"],"additionalProperties":false}"#,
);

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    match action {
        "imageTool" => config(js, &js.get_static(inputs, "0")?, hooks),
        _ => Err(js.error("TypeError", "Unknown Codex surface operation")),
    }
}

/// Renders the image once and lets core retain only its policy-managed content block.
fn captured<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let captured = js.object()?;
    js.spread(&captured, options.clone())?;
    let mut max = js.get(options, "maxBytes")?;
    if js.nullish(&max) {
        max = js.number(2_000_000.0);
    }
    js.set(&captured, "maxBytes", &max)?;
    let oauth = js.get(options, "oauth")?;
    if !js.is_undefined(&oauth) {
        let copy = js.object()?;
        js.spread(&copy, oauth)?;
        js.set(&captured, "oauth", &copy)?;
    }
    Ok(captured)
}

fn config<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let state = js.record(&[("captured", captured(js, options)?), ("hooks", hooks.clone())])?;
    let mut timeout = js.get(options, "timeoutMs")?;
    if js.nullish(&timeout) {
        timeout = js.number(180_000.0);
    }
    let execute = bind_callback(js, &state, move |[state, args, context]| {
        execute(js, state, args, context)
    })?;
    js.record(&[
        ("name", js.string("codex_generate_image")),
        (
            "description",
            js.string("Generate an image from a prompt using the connected Codex account. Returns image content."),
        ),
        ("parameters", js.parse(js.string(PARAMETERS))?),
        ("parse", js.function(move |[raw, _, _]| parse_args(js, &raw))?),
        ("timeoutMs", timeout),
        ("omitResultValue", js.boolean(true)),
        ("execute", execute),
        ("render", js.function(move |[value, _, _]| render(js, &value))?),
    ])
}

fn parse_args<J: Js>(js: J, raw: &J::Value) -> JsResult<J> {
    let prompt = if js.type_of(raw) == Type::Object && js.has(raw, "prompt")? {
        js.get(raw, "prompt")?
    } else {
        js.undefined()
    };
    match js.text(&prompt) {
        Some(text) if js.type_of(&prompt) == Type::String && !text.trim().is_empty() => {
            js.record(&[("prompt", prompt)])
        }
        _ => Err(js.error("TypeError", "codex_generate_image requires a non-empty prompt")),
    }
}

fn execute<J: Js>(js: J, state: J::Value, args: J::Value, context: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let hooks = js.get(&state, "hooks")?;
        let request = js.object()?;
        js.spread(&request, js.get(&state, "captured")?)?;
        js.set(&request, "prompt", &js.get(&args, "prompt")?)?;
        js.set(&request, "signal", &js.get(&context, "signal")?)?;
        let pending = js.call(&hooks, "generateCodexImage", &[request]);
        let result = match scope.wait_result(pending).await {
            Ok(result) => result,
            Err(thrown) => {
                let error = js.caught(thrown)?;
                return Err(js.throw(tool_error(js, &state, &context, error)?));
            }
        };
        let images = js.elements(&js.get(&result, "images")?)?;
        let mut sources = Vec::with_capacity(images.len());
        for image in images {
            let source = js.get(&image, "source")?;
            if js.text(&js.get(&source, "kind")?).as_deref() != Some("base64") {
                return Err(js.error("TypeError", "Codex Images requires inline output"));
            }
            sources.push(js.record(&[
                ("mediaType", js.get(&source, "mediaType")?),
                ("data", js.get(&source, "data")?),
            ])?);
        }
        js.array(&sources)
    })
}

fn tool_error<J: Js>(js: J, state: &J::Value, context: &J::Value, error: J::Value) -> JsResult<J> {
    js.call(&js.get(context, "signal")?, "throwIfAborted", &[])?;
    let hooks = js.get(state, "hooks")?;
    let tool = js.get(&hooks, "ToolError")?;
    let respond = |args: &[J::Value]| js.call(&tool, "respondToModel", args);
    let oauth = js.opt_get(&js.get(state, "captured")?, "oauth")?;
    if js.truthy(&js.opt_get(&js.opt_get(&oauth, "signal")?, "aborted")?) {
        return respond(&[js.string("Image generation was cancelled"), js.string("ABORTED")]);
    }
    let cause = || js.record(&[("cause", error.clone())]);
    if js.is_instance(&error, &js.get(&hooks, "CodexRefreshError")?)? {
        let code = js.get(&error, "code")?;
        return respond(&[js.string("Codex credential refresh failed"), code, cause()?]);
    }
    if js.is_instance(&error, &js.get(&hooks, "CodexImageError")?)? {
        return respond(&[js.get(&error, "message")?, js.get(&error, "code")?]);
    }
    let message = js.string("Codex image credentials are unavailable");
    respond(&[message, js.string("CODEX_IMAGE_CREDENTIAL"), cause()?])
}

fn render<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let mut blocks = Vec::new();
    for source in js.elements(value)? {
        let inline = js.record(&[("kind", js.string("base64"))])?;
        js.spread(&inline, source)?;
        blocks.push(js.record(&[("type", js.string("image")), ("source", inline)])?);
    }
    js.array(&blocks)
}
