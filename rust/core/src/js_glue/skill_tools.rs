use crate::skill::tools::{Denied, Kind};
mod definitions;
mod resource;

use super::{
    Js, JsResult, Type,
    callback::call_value,
    promise::promise,
    session::freeze,
    skill_catalog::{from_json, to_json},
    sync_policy,
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let name = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let first = js.get_static(args, "1")?;
    let second = js.get_static(args, "2")?;
    let third = js.get_static(args, "3")?;
    match name.as_str() {
        "options" => {
            let source = if js.nullish(&first) { js.object()? } else { first };
            let result = policy(js, "toolOptions", &Value::Null, |kind, key| {
                field(js, &source, kind, key.as_str().unwrap_or_default())
            })?;
            freeze(js, from_json(js, result)?)
        }
        "catalog" => catalog(js, first, &second, &third),
        "create" => definitions::create(js, first, second, (third, js.get_static(args, "4")?)),
        "activate" => activate(js, first, second, third),
        "render" => render(js, &first, &second),
        "units" => from_json(js, json!(units(js, &first)?)),
        "chunk" => words(
            js,
            &policy(
                js,
                "chunk",
                &json!({
                    "content": units(js, &first)?, "offset": to_json(js, second)?, "maxChars": to_json(js, third)?,
                }),
                |_, _| Ok(Value::Null),
            )?,
        ),
        "field" => field_value(
            js,
            &first,
            &js.text(&second).unwrap_or_default(),
            &js.text(&third).unwrap_or_default(),
        ),
        "parse" => parse(js, &js.text(&first).unwrap_or_default(), &second),
        _ => Err(js.error("TypeError", "Unknown skill tool operation")),
    }
}

fn policy<J: Js>(
    js: J,
    name: &str,
    input: &Value,
    mut effect: impl FnMut(&str, &Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    let mut thrown = None;
    let result = crate::skill::dispatch(name, input, &mut |kind, payload| {
        effect(kind, &payload).map_err(|error| {
            thrown = Some(error);
            json!({"handle": 0})
        })
    });
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            if let Some(thrown) = thrown {
                return Err(thrown);
            }
            let class = match error.get("name").and_then(Value::as_str) {
                Some("TypeError") => "TypeError",
                Some("RangeError") => "RangeError",
                _ => "Error",
            };
            let message = from_json(js, error.get("message").cloned().unwrap_or(Value::Null))?;
            Err(js.throw(js.new_instance(class, &[message])?))
        }
    }
}

fn units<J: Js>(js: J, text: &J::Value) -> JsResult<J, Vec<u16>> {
    let value = sync_policy::encode(js, text.clone())?;
    Ok(crate::js_json_utf16::units(value.as_str().unwrap_or_default()))
}

fn words<J: Js>(js: J, value: &Value) -> JsResult<J> {
    let words = value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_u64)
        .filter_map(|word| u16::try_from(word).ok());
    let text = crate::js_json_utf16::from_units(words);
    sync_policy::decode(js, Value::String(text))
}

fn field<J: Js>(js: J, input: &J::Value, kind: &str, key: &str) -> JsResult<J, Value> {
    to_json(js, field_value(js, input, kind, key)?)
}

fn field_value<J: Js>(js: J, input: &J::Value, kind: &str, key: &str) -> JsResult<J> {
    let value = js.get(input, key)?;
    if kind == "present" {
        return Ok(js.boolean(!js.is_undefined(&value)));
    }
    match js.type_of(&value) {
        Type::String | Type::Null | Type::Undefined => Ok(value),
        Type::Number if js.numeric(&value).is_some_and(f64::is_finite) => Ok(value),
        _ => Ok(js.boolean(false)),
    }
}

fn parse<J: Js>(js: J, name: &str, raw: &J::Value) -> JsResult<J> {
    let object = js.type_of(raw) == Type::Object && !js.is_array(raw)?;
    let result = policy(
        js,
        "toolArguments",
        &json!({"tool": name, "object": object}),
        |kind, key| field(js, raw, kind, key.as_str().unwrap_or_default()),
    )?;
    from_json(js, result)
}

fn catalog<J: Js>(js: J, instructions: J::Value, summaries: &J::Value, options: &J::Value) -> JsResult<J> {
    let mut visible = Vec::new();
    super::iterable::for_each(js, summaries, |skill| {
        let enabled = invocable(js, &skill)?;
        visible.extend(crate::skill::catalog::listed(skill, enabled));
        Ok(())
    })?;
    let result = policy(
        js,
        "catalog",
        &json!({
            "count": visible.len(), "maxChars": to_json(js, js.get_static(options, "maxCatalogChars")?)?,
        }),
        |_, index| {
            let skill = index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| visible.get(index))
                .ok_or_else(|| js.error("RangeError", "Invalid skill catalog index"))?;
            let mut fields = json!({
                "id": units(js, &js.get_static(skill, "id")?)?, "name": units(js, &js.get_static(skill, "name")?)?,
                "description": units(js, &js.get_static(skill, "description")?)?,
            });
            if !js.is_undefined(&js.get_static(skill, "whenToUse")?)
                && let Some(fields) = fields.as_object_mut()
            {
                fields.insert(
                    "whenToUse".into(),
                    json!(units(js, &js.get_static(skill, "whenToUse")?)?),
                );
            }
            Ok(fields)
        },
    )?;
    if result.is_null() {
        return Ok(instructions);
    }
    js.call_static(
        &instructions,
        "concat",
        &[js.string(crate::skill::catalog::SEPARATOR), words(js, &result)?],
    )
}

fn render<J: Js>(js: J, skill: &J::Value, max: &J::Value) -> JsResult<J> {
    let mut resources = Vec::new();
    super::iterable::for_each(js, &js.get_static(skill, "resourceManifest")?, |resource| {
        let mut row = json!({"path": units(js, &js.get_static(&resource, "path")?)?});
        for key in ["sizeChars", "sizeBytes"] {
            if !js.is_undefined(&js.get_static(&resource, key)?)
                && let Some(row) = row.as_object_mut()
            {
                let value = js.global_call("String", &[js.get_static(&resource, key)?])?;
                row.insert(key.into(), to_json(js, value)?);
            }
        }
        resources.push(row);
        Ok(())
    })?;
    let input = json!({
        "id": units(js, &js.get_static(skill, "id")?)?,
        "instructions": units(js, &js.get_static(skill, "instructions")?)?,
        "resources": resources, "maxChars": sync_policy::encode(js, max.clone())?,
    });
    words(js, &policy(js, "render", &input, |_, _| Ok(Value::Null))?)
}

fn find<J: Js>(js: J, catalog: &J::Value, id: &J::Value) -> JsResult<J> {
    let id = id.clone();
    let mut scope = super::callback::CallbackScope::new(js);
    let check = scope.function(move |[skill, _, _]| Ok(js.boolean(js.equal(&js.get_static(&skill, "id")?, &id))))?;
    js.call_static(&js.call_static(catalog, "summaries", &[])?, "find", &[check])
}

fn invocable<J: Js>(js: J, skill: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.get_static(&js.get_static(skill, "invocation")?, "modelInvocable")?))
}

fn activate<J: Js>(js: J, catalog: J::Value, id: J::Value, options: J::Value) -> JsResult<J> {
    promise(js, |scope| async move {
        let summary = find(js, &catalog, &id)?;
        if let Err(error) = Kind::Load.invocation(visibility(js, &summary)?, false) {
            return activation_error(js, error, id);
        }
        let skill = call_value(js, &scope, "skill.activate", || {
            js.call_static(&catalog, "activate", &[id.clone(), options])
        })
        .await?;
        if let Err(error) = Denied::loaded(visibility(js, &skill)?, |allowed| *allowed) {
            return activation_error(js, error, id);
        }
        Ok(skill)
    })
}

fn visibility<J: Js>(js: J, skill: &J::Value) -> JsResult<J, Option<bool>> {
    if js.is_undefined(skill) {
        Ok(None)
    } else {
        invocable(js, skill).map(Some)
    }
}

fn activation_error<J: Js>(js: J, Denied(prefix, suffix): Denied, id: J::Value) -> JsResult<J> {
    let message = js.call_static(&js.string(prefix), "concat", &[id, js.string(suffix)])?;
    Err(js.throw(js.new_instance("Error", &[message])?))
}
