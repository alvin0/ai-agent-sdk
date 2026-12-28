//! The controls of the deep mode when hooks of the application hear about their calls. The engine
//! runs a control itself, so its body here only gives the arguments back.
use super::{Js, JsResult};
use crate::run_engine::control_arguments;

/// The definition of a control, or nothing if no control has this name.
pub(in crate::js_glue) fn tool<J: Js>(js: J, name: &J::Value) -> JsResult<J> {
    let label = js.text(name).unwrap_or_default();
    if control_arguments(&label, "null").is_none() {
        return Ok(js.undefined());
    }
    let parse = js.variadic(name, |js, name, args| {
        let args = args.first().cloned().unwrap_or_else(|| js.undefined());
        let label = js.text(&name).unwrap_or_default();
        let args = js.text(&js.stringify(args)?);
        match control_arguments(&label, args.as_deref().unwrap_or("null")) {
            Some(Ok(args)) => js.parse(js.string(&args)),
            Some(Err(message)) => Err(js.error("Error", &message)),
            None => Ok(js.undefined()),
        }
    })?;
    js.record_static(&[
        ("name", name.clone()),
        ("parse", parse),
        ("execute", js.entry("control-arguments", |_, [args, ..]| Ok(args))?),
    ])
}
