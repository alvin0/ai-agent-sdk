mod projection;

use crate::js_glue::{Js, JsResult, session::freeze};

pub(super) fn handle<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let hooks = js.get(args, "4")?;
    let project = js.entry("runtime.project", project)?;
    js.call_static(&hooks, "runtimeEvents", &[args.clone(), project])
}

struct Context<J: Js> {
    js: J,
    options: J::Value,
    hooks: J::Value,
}

fn project<J: Js>(js: J, [kind, phase, frame]: [J::Value; 3]) -> JsResult<J> {
    let kind = js.text(&kind);
    if kind.as_deref() == Some("text-delta") {
        return Ok(js.string(crate::composition::delta_type(js.text(&phase).as_deref())));
    }
    let [options, hooks, event] = js.read_slots(&frame, ["options", "hooks", "event"])?;
    let context = Context { js, options, hooks };
    let Some(kind) = kind else {
        return context.terminal(&event, js.truthy(&phase));
    };
    Ok(context.project(&event, &kind)?.unwrap_or_else(|| js.undefined()))
}

impl<J: Js> Context<J> {
    fn terminal(&self, value: &J::Value, failed: bool) -> JsResult<J> {
        let js = self.js;
        let content = if !failed && js.equal(&js.get(value, "status")?, &js.string("success")) {
            js.record(&[
                ("type", js.string("usage")),
                ("usage", js.get(value, "usage")?),
                ("report", value.clone()),
            ])?
        } else {
            let errors = js.get(value, "errors")?;
            let mut error = js.call(&errors, "at", &[js.number(-1.0)])?;
            if js.nullish(&error) {
                let coverage = js.get(&js.get(value, "usage")?, "coverage")?;
                error = freeze(
                    js,
                    js.record(&[
                        ("code", js.string("AGENT_RUN_FAILED")),
                        ("stage", js.string("agent-run")),
                        ("message", js.string("Agent operation failed")),
                        ("usageCoverage", coverage.clone()),
                        (
                            "possiblyBilledAttemptsWithoutUsage",
                            js.get(&coverage, "possiblyBilledAttemptsWithoutUsage")?,
                        ),
                    ])?,
                )?;
            }
            js.record(&[
                ("type", js.string("error")),
                ("error", error),
                ("report", value.clone()),
            ])?
        };
        Ok(content)
    }
}
