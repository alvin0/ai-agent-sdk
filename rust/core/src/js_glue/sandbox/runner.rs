use super::{Js, JsResult};
use crate::sandbox::node::runner::{self, Exit, Probe};
use serde_json::json;

pub(super) fn probe<J: Js>(js: J, input: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let id = js.get(input, "0")?;
    let workspace = js.get(input, "1")?;
    let timeout = js.get(input, "2")?;
    let descriptor = js.get(&js.get(hooks, "descriptors")?, &js.text(&id).unwrap_or_default())?;
    let program = js.get(&descriptor, "program")?;
    let name = js.text(&id).unwrap_or_default();
    let accepted = crate::js_glue::sync_policy::run_effects(
        js,
        |host| runner::with_effects(&name, host),
        |effect, payload| {
            let (probe, args) = match effect {
                "runnerVersion" => (Probe::Version, js.array(&[js.string("--version")])?),
                "runnerBubblewrap" => {
                    let restricted = payload.as_bool().unwrap_or(false);
                    let variant = js.string(if restricted { "restricted" } else { "full" });
                    (
                        Probe::Bubblewrap { restricted },
                        js.invoke(
                            &js.get(hooks, "bwrapProbeArgs")?,
                            &js.undefined(),
                            &[workspace.clone(), variant],
                        )?,
                    )
                }
                "runnerSeatbelt" => (
                    Probe::Seatbelt,
                    js.invoke(&js.get(hooks, "seatbeltProbeArgs")?, &js.undefined(), &[])?,
                ),
                _ => return Err(js.error("Error", "Unknown runner probe effect")),
            };
            let Exit {
                success,
                stdout,
                stderr,
            } = attempt(js, hooks, [program.clone(), args, timeout.clone()], probe)?;
            Ok(json!({ "success": success, "stdout": stdout, "stderr": stderr }))
        },
    )?;
    Ok(js.boolean(accepted.as_bool().unwrap_or(false)))
}

fn attempt<J: Js>(js: J, hooks: &J::Value, [program, args, timeout]: [J::Value; 3], probe: Probe) -> JsResult<J, Exit> {
    let execute = || {
        let settings = js.record(&[("timeout", timeout)])?;
        if probe == Probe::Version {
            js.define(&settings, "encoding", &js.string("utf8"))?;
        }
        let stdio = match probe {
            Probe::Version => js.array(&["ignore", "pipe", "pipe"].map(|mode| js.string(mode)))?,
            Probe::Bubblewrap { .. } => {
                js.array(&["ignore", "ignore", "ignore", "pipe"].map(|mode| js.string(mode)))?
            }
            Probe::Seatbelt => js.string("ignore"),
        };
        js.define(&settings, "stdio", &stdio)?;
        js.define(&settings, "windowsHide", &js.boolean(true))?;
        let args = if probe == Probe::Version {
            args
        } else {
            crate::js_glue::iterable::collect(js, &args)?
        };
        let result = js.invoke(
            &js.get(hooks, "spawnSync")?,
            &js.undefined(),
            &[program, args, settings],
        )?;
        let success =
            js.is_undefined(&js.get(&result, "error")?) && js.equal(&js.get(&result, "status")?, &js.number(0.0));
        let text = |key| -> JsResult<J, String> { Ok(js.text(&js.get(&result, key)?).unwrap_or_default()) };
        let (stdout, stderr) = if success && probe == Probe::Version {
            (text("stdout")?, text("stderr")?)
        } else {
            (String::new(), String::new())
        };
        Ok(Exit {
            success,
            stdout,
            stderr,
        })
    };
    execute().or_else(|error| {
        js.caught(error)?;
        Ok(Exit {
            success: false,
            stdout: String::new(),
            stderr: String::new(),
        })
    })
}
