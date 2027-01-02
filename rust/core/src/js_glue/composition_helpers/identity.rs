//! Capture a live identity snapshot in JavaScript getter order.
use super::super::{Js, JsResult, callback::bind_callback};
use super::hook;
use crate::agent_definition::capabilities::{self, Scope};

pub(super) fn assert_snapshot<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let mut skills = js.get(&input, "skills")?;
    if js.nullish(&skills) {
        skills = js.array(&[])?;
    }
    let enabled = skills_enabled(js, &js.get(&input, "allowedSkillIds")?, &skills)?;
    let host = names(js, &input, "tools")?;
    let native = names(js, &input, "nativeTools")?;
    let additional = js.get(&input, "additionalToolNames")?;
    let extra = if js.nullish(&additional) {
        Vec::new()
    } else {
        js.elements(&js.call(&js.global_value("Array")?, "from", &[additional])?)?
    };
    capabilities::validate(
        [host, native, extra],
        capabilities::reservations(enabled).map(|name| js.string(name)),
        |scope| ids_of(js, &skills, scope),
        |scope, list| {
            hook(
                js,
                hooks,
                "assertCapabilityIdentityNamespace",
                &[js.string(scope.code()), js.string(scope.name()), js.array(&list)?],
            )
            .map(drop)
        },
    )?;
    Ok(js.undefined())
}

fn names<J: Js>(js: J, input: &J::Value, field: &str) -> JsResult<J, Vec<J::Value>> {
    let list = js.get(input, field)?;
    if js.nullish(&list) {
        return Ok(Vec::new());
    }
    let name = js.function(move |[tool, _, _]| js.get(&tool, "name"))?;
    js.elements(&js.call(&list, "map", &[name])?)
}

fn skills_enabled<J: Js>(js: J, allowed: &J::Value, skills: &J::Value) -> JsResult<J, bool> {
    let allowed_length = || -> JsResult<J> {
        if js.nullish(allowed) {
            Ok(js.undefined())
        } else {
            js.get(allowed, "length")
        }
    };
    capabilities::enabled(
        js.numeric(&allowed_length()?),
        || Ok(js.numeric(&js.get(skills, "length")?).unwrap_or_default()),
        || {
            let length = allowed_length()?;
            let length = if js.nullish(&length) { js.number(0.0) } else { length };
            Ok(js.numeric(&js.global_call("Number", &[length])?).unwrap_or_default())
        },
    )
}

fn ids_of<J: Js>(js: J, skills: &J::Value, scope: Scope) -> JsResult<J, Vec<J::Value>> {
    let wanted = js.string(match scope {
        Scope::Skill => "skill",
        Scope::Provider => crate::skill::provider::identity::PROVIDER_KIND,
        Scope::Tool => "tool",
    });
    let matches = bind_callback(js, &wanted, move |[wanted, source, _]| {
        Ok(js.boolean(js.equal(&js.get(&source, "kind")?, &wanted)))
    })?;
    let id = js.function(move |[source, _, _]| js.get(&source, "id"))?;
    js.elements(&js.call(&js.call(skills, "filter", &[matches])?, "map", &[id])?)
}
