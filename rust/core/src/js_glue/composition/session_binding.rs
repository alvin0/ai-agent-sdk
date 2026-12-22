use super::session_config::{assert_identity, hook};
use crate::js_glue::{Js, JsResult, Type, callback::callback_with, session::freeze};

pub(super) fn factory<J: Js>(js: J, hooks: J::Value) -> JsResult<J> {
    let bindings = js.new_instance("WeakMap", &[])?;
    let map = bindings.clone();
    let create_hooks = hooks.clone();
    let create = js.function(move |[host, definition, _]| create_agent(js, (&map, &create_hooks), host, definition))?;
    let map = bindings.clone();
    let prepare_hooks = hooks.clone();
    let prepare =
        js.function(move |[host, agent, input]| prepare(js, (&map, &prepare_hooks), (host, agent), &input))?;
    let owns = js.function(move |[host, agent, _]| {
        if js.type_of(&agent) != Type::Object {
            return Ok(js.boolean(false));
        }
        let binding = js.call(&bindings, "get", &[agent])?;
        Ok(js.boolean(!js.is_undefined(&binding) && js.equal(&js.get(&binding, "host")?, &host)))
    })?;
    js.record(&[("create", create), ("prepare", prepare), ("owns", owns)])
}

fn create_agent<J: Js>(
    js: J,
    (bindings, hooks): (&J::Value, &J::Value),
    host: J::Value,
    definition: J::Value,
) -> JsResult<J> {
    let agent = js.record(&[("model", js.get(&definition, "model")?)])?;
    let binding = freeze(js, js.record(&[("host", host), ("definition", definition)])?)?;
    let data = js.record(&[("binding", binding.clone()), ("hooks", hooks.clone())])?;
    for (name, dispatch) in [
        ("generate", "run"),
        ("stream", "stream"),
        ("createSession", ""),
        ("resumeSession", ""),
    ] {
        js.define(
            &agent,
            name,
            &callback_with(js, &data, move |js, data, args| {
                let binding = js.get(&data, "binding")?;
                let hooks = js.get(&data, "hooks")?;
                let host = js.get(&binding, "host")?;
                let definition = js.get(&binding, "definition")?;
                let first = args.first().cloned().unwrap_or_else(|| js.undefined());
                let second = args.get(1).cloned().unwrap_or_else(|| js.undefined());
                match name {
                    "createSession" => hook(js, &hooks, "createRuntimeSession", &[host, definition, first]),
                    "resumeSession" => {
                        let context = js.record(&[("snapshot", first)])?;
                        hook(js, &hooks, "createRuntimeSession", &[host, definition, second, context])
                    }
                    _ => {
                        let context = js.record(&[("oneShot", js.boolean(true))])?;
                        let session = hook(
                            js,
                            &hooks,
                            "createRuntimeSession",
                            &[host, definition, js.object()?, context],
                        )?;
                        js.call(&session, dispatch, &[first, second])
                    }
                }
            })?,
        )?;
    }
    let agent = freeze(js, agent)?;
    js.call(bindings, "set", &[agent.clone(), binding])?;
    Ok(agent)
}

fn prepare<J: Js>(
    js: J,
    (map, hooks): (&J::Value, &J::Value),
    (host, agent): (J::Value, J::Value),
    input: &J::Value,
) -> JsResult<J> {
    let binding = js.call(map, "get", &[agent])?;
    if js.is_undefined(&binding) || !js.equal(&js.get(&binding, "host")?, &host) {
        let error = js.construct(
            &js.get(hooks, "AgentSdkError")?,
            &[
                js.string("Runtime team members must be agents from the same runtime"),
                js.string("TEAM_AGENT_OWNERSHIP_INVALID"),
            ],
        )?;
        return Err(js.throw(error));
    }
    let definition = js.get(&binding, "definition")?;
    let options = js.get(input, "options")?;
    assert_identity(
        js,
        hooks,
        (&js.get(&definition, "legacy")?, &options),
        Some(js.get(input, "additionalToolNames")?),
    )?;
    let data = js.record(&[
        ("host", host),
        ("definition", definition),
        ("options", options),
        ("hooks", hooks.clone()),
    ])?;
    callback_with(js, &data, |js, data, args| {
        let attachment = args.first().cloned().unwrap_or_else(|| js.undefined());
        let options = js.get(&data, "options")?;
        let context = js.record(&[
            ("team", js.get(&attachment, "team")?),
            ("ownerSignal", js.get(&attachment, "ownerSignal")?),
            ("preparedTeamOptions", options.clone()),
        ])?;
        let view = hook(
            js,
            &js.get(&data, "hooks")?,
            "createRuntimeSession",
            &[js.get(&data, "host")?, js.get(&data, "definition")?, options, context],
        )?;
        freeze(
            js,
            js.record(&[("view", view.clone()), ("port", js.get(&view, "teamPort")?)])?,
        )
    })
}
