use super::{Js, JsResult, Type};
use crate::js_glue::callback::bind_callback;

pub(super) fn immediate<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let effect = js.get_static(args, "1")?;
    let direct = js.get_static(args, "2")?;
    let action = js.text(&js.get_static(&effect, "kind")?).unwrap_or_default();
    let get = |key| js.get_static(&effect, key);
    let required = |name, missing| {
        let callback = js.opt_get_static(&direct, name)?;
        if js.is_undefined(&callback) {
            return Err(js.error("Error", missing));
        }
        Ok(callback)
    };
    let (kind, key, result) = match action.as_str() {
        "terminalRecovery" => {
            let render = || {
                let hooks = js.opt_get_static(&direct, "hooks")?;
                js.opt_call(&hooks, "onTerminalRecovery", &[get("context")?])
            };
            ("terminalRecovered", "formatted", render())
        }
        "validateOutput" => {
            let callback = required("validateOutput", "Missing output validator")?;
            let validate = || {
                let input = js.call_static(&js.global_value("JSON")?, "parse", &[get("text")?])?;
                js.invoke(&callback, &js.undefined(), &[input])
            };
            ("outputValidated", "valid", validate())
        }
        "renderToolError" => {
            let callback = required("renderToolError", "Missing tool error renderer")?;
            let render = || js.invoke(&callback, &js.undefined(), &[js.freeze_object(get("failure")?)?]);
            ("toolErrorRendered", "text", render())
        }
        "finalPrompt" | "finalConfirmed" => {
            let caller = required("finalize", "Missing finalize callbacks")?;
            return finalize(js, &caller, &effect);
        }
        _ => return Err(js.error("TypeError", "Unknown immediate callback")),
    };
    let value = match result {
        Ok(_) if key == "valid" => js.boolean(true),
        Ok(v) if js.type_of(&v) == Type::String => v,
        other => {
            if let Err(e) = other {
                js.caught(e)?;
            }
            match key {
                "valid" => js.boolean(false),
                "formatted" => js.null(),
                _ => js.undefined(),
            }
        }
    };
    js.record_static(&[("kind", js.string(kind)), ("id", get("id")?), (key, value)])
}

/// Ask the caller of a turn about an answer that has to be confirmed. Its error ends the run.
fn finalize<J: Js>(js: J, caller: &J::Value, effect: &J::Value) -> JsResult<J> {
    let [kind, id, text, reason] = js.read_slots(effect, ["kind", "id", "text", "reason"])?;
    let confirms = js.equal(&kind, &js.string("finalConfirmed"));
    let (kind, answer) = if confirms {
        let confirmed = js.call_static(caller, "confirmed", &[])?;
        let confirmed = js.equal(&confirmed, &js.boolean(true));
        ("finalConfirmed", ("confirmed", js.boolean(confirmed)))
    } else {
        let forced = js.record_static(&[("text", text), ("reason", reason)])?;
        let message = js.call_static(caller, "prompt", &[forced])?;
        ("finalPrompted", ("message", message))
    };
    js.record_static(&[("kind", js.string(kind)), ("id", id), answer])
}

pub(super) fn teardown<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let ms = js.opt_get_static(&js.get_static(args, "1")?, "modelTeardownMs")?;
    if js.nullish(&ms) {
        js.get_static(args, "2")
    } else {
        Ok(ms)
    }
}

pub(super) fn lifecycle_admission<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let direct = js.get_static(args, "1")?;
    let lifecycle = js.opt_get_static(&direct, "lifecycle")?;
    if js.is_undefined(&lifecycle) {
        return Err(js.error("Error", "Missing lifecycle admission capability"));
    }
    let at = |k| js.get_static(args, k);
    let timing = js.opt_get_static(&at("4")?, "hookTiming")?;
    if js.is_undefined(&timing) {
        return js.invoke(
            &at("5")?,
            &js.undefined(),
            &[
                lifecycle,
                at("2")?,
                at("3")?,
                js.get_static(&direct, "lifecycleIdentity")?,
            ],
        );
    }
    let data = js.array(&[at("5")?, lifecycle, at("2")?, direct])?;
    let admit = bind_callback(js, &data, move |[data, signal, _]| {
        let get = |k| js.get_static(&data, k);
        js.invoke(
            &get("0")?,
            &js.undefined(),
            &[
                get("1")?,
                get("2")?,
                signal,
                js.get_static(&get("3")?, "lifecycleIdentity")?,
            ],
        )
    })?;
    js.invoke(&at("6")?, &js.undefined(), &[at("3")?, timing, admit])
}

pub(super) fn sources<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let direct = at("1")?;
    let skills = at("2")?;
    let mut snapshot = js.opt_call(&direct, "prepareToolSources", &[at("3")?])?;
    if js.nullish(&snapshot) {
        if js.is_undefined(&skills) {
            return Err(js.error("Error", "Missing tool-source snapshot capability"));
        }
        snapshot = js.record_static(&[
            ("tools", js.array(&[])?),
            ("references", js.array(&[])?),
            ("requestLimit", js.get_static(&skills, "requestLimit")?),
        ])?;
    }
    if !js.is_undefined(&direct) && !js.is_undefined(&skills) {
        js.set_static(&direct, "forcedSystem", &js.get_static(&skills, "forcedSystem")?)?;
    }
    let get = |k| js.get_static(&snapshot, k);
    let tools = js.call_static(&at("4")?, "concat", &[get("tools")?])?;
    js.invoke(&at("5")?, &js.undefined(), &[tools])?;
    let registrations = js.invoke(&at("6")?, &js.undefined(), &[get("tools")?])?;
    let row = js.record_static(&[
        ("tools", registrations),
        ("references", get("references")?),
        ("requestLimit", get("requestLimit")?),
    ])?;
    js.record_static(&[
        ("kind", js.string("toolSourcesPrepared")),
        ("id", at("7")?),
        ("snapshot", row),
    ])
}
