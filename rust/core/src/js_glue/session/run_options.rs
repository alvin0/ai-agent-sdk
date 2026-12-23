use crate::js_glue::{
    Js, JsResult,
    handles::Handles,
    sync_policy::{at, decode, fields, overlay, run, slot, text},
};
use serde_json::{Value, json};

pub(in crate::js_glue) fn stream<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "0")?;
    let invocation = js.get_static(args, "1")?;
    let accounting = js.get_static(args, "2")?;
    let spill = js.get_static(args, "3")?;
    let run_agent = js.get_static(args, "4")?;
    let mut handles = Handles::new(js)?;
    let result = run(
        js,
        (crate::agent_definition::policy, "sessionRunOptions", &Value::Null),
        |kind, input| {
            let value = match kind {
                "catalog" => js.call_static(&host, "effectiveCatalog", &[])?,
                "invocationFormat" => {
                    let format = js.get_static(&invocation, "outputFormat")?;
                    if js.nullish(&format) { js.undefined() } else { format }
                }
                "configuration" => js.call_static(&host, "callConfig", std::slice::from_ref(&invocation))?,
                "hasNativeTools" => {
                    let definition = js.get_static(&host, "definition")?;
                    let count = js.get_static(&js.get_static(&definition, "nativeTools")?, "length")?;
                    return Ok(json!(!js.equal(&count, &js.number(0.0))));
                }
                "instructions" => js.call_static(
                    &host,
                    "systemInstructions",
                    &[js.get_static(&host, "activeAdditionalInstructions")?],
                )?,
                "spillStore" => spill.clone(),
                "hooks" => js.call_static(&host, "combinedHooks", std::slice::from_ref(&accounting))?,
                "accounting" => accounting.clone(),
                "logger" => {
                    if js.nullish(&accounting) {
                        js.undefined()
                    } else {
                        js.get_static(&js.get_static(&accounting, "modelInvocation")?, "logger")?
                    }
                }
                "traceBase" => overlay(js, js.get_static(&js.get_static(&host, "options")?, "trace")?)?,
                "trace" => {
                    let trace = overlay(js, handles.get(slot(&input, 0)))?;
                    js.spread(&trace, fields(js, slot(&input, 1).clone(), |slot| handles.get(slot))?)?;
                    trace
                }
                "mode" => return text(js, js.get_static(&js.get_static(&host, "definition")?, "mode")?),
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
        Some("definition") => js.get_static(host, "definition")?,
        Some("options") => js.get_static(host, "options")?,
        Some("limits") => js.get_static(host, "runtimeLimits")?,
        Some("invocation") => invocation.clone(),
        _ => host.clone(),
    };
    at(js, &source, slot(input, 1).clone())
}
