//! `composeTeam`: the policy decides member order and roles; this creates or adopts the team and
//! attaches one session per member with its merged options.

use super::super::{Js, JsResult, callback::bind_callback};

/// `{ team, sessions, session(name) }` for a defined team's members.
pub(super) fn compose<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let sessions = js.new_instance("Map", &[])?;
    let state = js.record_static(&[
        ("hooks", hooks.clone()),
        ("options", options),
        ("sessions", sessions.clone()),
        ("team", js.undefined()),
    ])?;
    let effect = bind_callback(js, &state, move |[state, effect, raw]| {
        compose_effect(js, &state, js.text(&effect).as_deref(), raw)
    })?;
    js.call_static(hooks, "agentPolicy", &[js.string("teamCompose"), js.null(), effect])?;
    let lookup = bind_callback(js, &state, move |[state, name, _]| {
        let found = js.call_static(&js.get_static(&state, "sessions")?, "get", std::slice::from_ref(&name))?;
        if !js.nullish(&found) {
            return Ok(found);
        }
        let name = js.global_call("String", &[name])?;
        js.call_static(
            &js.get_static(&state, "hooks")?,
            "agentPolicy",
            &[js.string("teamComposedMemberMissing"), name],
        )
    })?;
    js.record_static(&[
        ("team", js.get_static(&state, "team")?),
        ("sessions", sessions),
        ("session", lookup),
    ])
}

fn member<J: Js>(js: J, options: &J::Value, index: &J::Value) -> JsResult<J> {
    let key = js
        .text(&js.global_call("String", std::slice::from_ref(index))?)
        .unwrap_or_default();
    js.get(&js.get_static(options, "members")?, &key)
}

fn compose_effect<J: Js>(js: J, state: &J::Value, effect: Option<&str>, raw: J::Value) -> JsResult<J> {
    let options = js.get_static(state, "options")?;
    match effect {
        Some("members") => {
            let members = js.get_static(&options, "members")?;
            if !js.is_array(&members)? {
                return Ok(js.number(0.0));
            }
            js.get_static(&js.get_static(&options, "members")?, "length")
        }
        Some("lead") => {
            let member = member(js, &options, &raw)?;
            Ok(js.boolean(js.equal(&js.opt_get_static(&member, "role")?, &js.string("lead"))))
        }
        Some("team") => {
            let hooks = js.get_static(state, "hooks")?;
            let team = js.get_static(&options, "team")?;
            let class = js.get_static(&hooks, "AgentTeam")?;
            let team = if js.is_instance(&team, &class)? {
                js.get_static(&options, "team")?
            } else {
                js.construct(
                    &js.get_static(&hooks, "AgentTeam")?,
                    &[js.get_static(&options, "team")?],
                )?
            };
            js.set_static(state, "team", &team)?;
            Ok(js.null())
        }
        Some("identity") => {
            let member = member(js, &options, &raw)?;
            let mut name = js.get_static(&member, "name")?;
            if js.nullish(&name) {
                name = js.get_static(&js.get_static(&member, "agent")?, "id")?;
            }
            js.record_static(&[("name", name), ("role", js.get_static(&member, "role")?)])
        }
        Some("attach") => attach(js, state, &options, &raw),
        _ => {
            js.call_static(&js.get_static(state, "team")?, "detach", &[raw])?;
            Ok(js.null())
        }
    }
}

/// `sessions.set(name, member.agent.createSession({ ...shared, ...own, registry, team }))`.
fn attach<J: Js>(js: J, state: &J::Value, options: &J::Value, raw: &J::Value) -> JsResult<J> {
    let index = js.get_static(raw, "index")?;
    let name = js.get_static(raw, "name")?;
    let role = js.get_static(raw, "role")?;
    let member = member(js, options, &index)?;
    let agent = js.get_static(&member, "agent")?;
    let create = js.get_static(&agent, "createSession")?;
    let session_options = js.object()?;
    js.spread(&session_options, js.get_static(options, "sessionOptions")?)?;
    js.spread(&session_options, js.get_static(&member, "sessionOptions")?)?;
    let mut registry = js.get_static(&member, "registry")?;
    if js.nullish(&registry) {
        registry = js.get_static(options, "registry")?;
    }
    js.set_static(&session_options, "registry", &registry)?;
    let team = js.record_static(&[("team", js.get_static(state, "team")?), ("name", name.clone())])?;
    if js.type_of(&role) != super::super::Type::Null {
        js.define(&team, "role", &role)?;
    }
    for (field, key) in [
        ("description", "description"),
        ("collaborationInstructions", "instructions"),
        ("tools", "tools"),
    ] {
        if !js.is_undefined(&js.get(&member, field)?) {
            js.define(&team, key, &js.get(&member, field)?)?;
        }
    }
    js.set_static(&session_options, "team", &team)?;
    let session = js.invoke(&create, &agent, &[session_options])?;
    js.call_static(&js.get_static(state, "sessions")?, "set", &[name, session])?;
    Ok(js.null())
}
