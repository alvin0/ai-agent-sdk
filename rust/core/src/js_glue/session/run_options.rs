use crate::js_glue::{
    Js, JsResult,
    handles::Handles,
    sync_policy::{at, decode, fields, overlay, run, slot, text},
};
use serde_json::{Value, json};

pub(in crate::js_glue) fn stream<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get(args, "0")?;
    let invocation = js.get(args, "1")?;
    let accounting = js.get(args, "2")?;
    let spill = js.get(args, "3")?;
    let run_agent = js.get(args, "4")?;
    let mut handles = Handles::new(js)?;
    let result = run(
        js,
        (crate::agent_definition::policy, "sessionRunOptions", &Value::Null),
        |kind, input| {
            let value = match kind {
                "catalog" => js.call(&host, "effectiveCatalog", &[])?,
                "invocationFormat" => {
                    let format = js.get(&invocation, "outputFormat")?;
                    if js.nullish(&format) { js.undefined() } else { format }
                }
                "configuration" => js.call(&host, "callConfig", std::slice::from_ref(&invocation))?,
                "hasNativeTools" => {
                    let definition = js.get(&host, "definition")?;
                    let count = js.get(&js.get(&definition, "nativeTools")?, "length")?;
                    return Ok(json!(!js.equal(&count, &js.number(0.0))));
                }
                "instructions" => js.call(
                    &host,
                    "systemInstructions",
                    &[js.get(&host, "activeAdditionalInstructions")?],
                )?,
                "spillStore" => spill.clone(),
                "hooks" => js.call(&host, "combinedHooks", std::slice::from_ref(&accounting))?,
                "accounting" => accounting.clone(),
                "logger" => {
                    if js.nullish(&accounting) {
                        js.undefined()
                    } else {
                        js.get(&js.get(&accounting, "modelInvocation")?, "logger")?
                    }
                }
                "traceBase" => overlay(js, js.get(&js.get(&host, "options")?, "trace")?)?,
                "trace" => {
                    let trace = overlay(js, handles.get(slot(&input, 0)))?;
                    js.spread(&trace, fields(js, slot(&input, 1).clone(), |slot| handles.get(slot))?)?;
                    trace
                }
                "mode" => return text(js, js.get(&js.get(&host, "definition")?, "mode")?),
                "literal" => decode(js, input)?,
                "object" => fields(js, input, |slot| handles.get(slot))?,
                "read" => read(js, &host, &invocation, &input)?,
                _ => return Err(js.error("Error", "Unknown agent run options effect")),
            };
            handles.optional(value)
        },
    )?;
    js.invoke(&run_agent, &js.undefined(), &[handles.get(&result)])
}

fn read<J: Js>(js: J, host: &J::Value, invocation: &J::Value, input: &Value) -> JsResult<J> {
    let source = match slot(input, 0).as_str() {
        Some("definition") => js.get(host, "definition")?,
        Some("options") => js.get(host, "options")?,
        Some("limits") => js.get(host, "runtimeLimits")?,
        Some("invocation") => invocation.clone(),
        _ => host.clone(),
    };
    at(js, &source, slot(input, 1).clone())
}
