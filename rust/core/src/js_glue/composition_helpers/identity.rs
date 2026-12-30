//! Executable identity checks for one agent/session snapshot: tool names (with the skill tools
//! when skills can run), skill ids and skill provider ids must each be unique.

use super::super::{Js, JsResult, callback::bind_callback};
use super::hook;

pub(super) fn assert_snapshot<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let mut skills = js.get(&input, "skills")?;
    if js.nullish(&skills) {
        skills = js.array(&[])?;
    }
    let enabled = skills_enabled(js, &js.get(&input, "allowedSkillIds")?, &skills)?;
    let mut names = Vec::new();
    for field in ["tools", "nativeTools"] {
        let list = js.get(&input, field)?;
        if js.nullish(&list) {
            continue;
        }
        let name = js.function(move |[tool, _, _]| js.get(&tool, "name"))?;
        names.extend(js.elements(&js.call(&list, "map", &[name])?)?);
    }
    let additional = js.get(&input, "additionalToolNames")?;
    if !js.nullish(&additional) {
        names.extend(js.elements(&js.call(&js.global_value("Array")?, "from", &[additional])?)?);
    }
    if enabled {
        let reserved = crate::skill::tool_names::SKILL_TOOL_NAMES;
        names.extend(reserved.iter().map(|name| js.string(name)));
    }
    let assert = |code: &str, namespace: &str, list: J::Value| {
        hook(
            js,
            hooks,
            "assertCapabilityIdentityNamespace",
            &[js.string(code), js.string(namespace), list],
        )
    };
    assert(
        crate::agent_definition::capabilities::TOOL_CONFLICT,
        "tool-name",
        js.array(&names)?,
    )?;
    assert("SKILL_ID_CONFLICT", "skill-id", ids_of(js, &skills, "skill")?)?;
    assert(
        "SKILL_PROVIDER_ID_CONFLICT",
        "skill-provider-id",
        ids_of(js, &skills, "skill-provider")?,
    )?;
    Ok(js.undefined())
}

/// `allowed?.length !== 0 && (skills.length > 0 || (allowed?.length ?? 0) > 0)`.
fn skills_enabled<J: Js>(js: J, allowed: &J::Value, skills: &J::Value) -> JsResult<J, bool> {
    let allowed_length = || -> JsResult<J> {
        if js.nullish(allowed) {
            Ok(js.undefined())
        } else {
            js.get(allowed, "length")
        }
    };
    if js.equal(&allowed_length()?, &js.number(0.0)) {
        return Ok(false);
    }
    if js
        .numeric(&js.get(skills, "length")?)
        .is_some_and(|length| length > 0.0)
    {
        return Ok(true);
    }
    let length = allowed_length()?;
    let length = if js.nullish(&length) { js.number(0.0) } else { length };
    Ok(js
        .numeric(&js.global_call("Number", &[length])?)
        .is_some_and(|length| length > 0.0))
}

/// `skills.filter(source => source.kind === kind).map(source => source.id)`.
fn ids_of<J: Js>(js: J, skills: &J::Value, kind: &str) -> JsResult<J> {
    let wanted = js.string(kind);
    let matches = bind_callback(js, &wanted, move |[wanted, source, _]| {
        Ok(js.boolean(js.equal(&js.get(&source, "kind")?, &wanted)))
    })?;
    let id = js.function(move |[source, _, _]| js.get(&source, "id"))?;
    js.call(&js.call(skills, "filter", &[matches])?, "map", &[id])
}
