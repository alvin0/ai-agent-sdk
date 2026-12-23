mod code_mode;

use super::freeze;
use crate::js_glue::{
    Js, JsResult,
    handles::Handles,
    iterable,
    sync_policy::{at, fields, run, text},
};
use serde_json::{Value, json};

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let first = js.get_static(args, "1")?;
    let second = js.get_static(args, "2")?;
    let third = js.get_static(args, "3")?;
    let fourth = js.get_static(args, "4")?;
    match method.as_str() {
        "sections" => sections(js, [first, second, third]),
        "sources" => sources(js, &first, &second),
        "skillCatalog" => skill_catalog(js, [first, second, third, fourth], js.get_static(args, "5")?),
        "toolCatalog" => js.invoke(
            &js.get_static(args, "5")?,
            &js.undefined(),
            &[first, second, join(js, third, fourth)?],
        ),
        "team" => team(js, &first),
        "peers" => super::managed::peers::open(js, [first, second, third, fourth]),
        "captureWorker" => super::managed::setup::capture::capture(js, [first, second, third, fourth]),
        "overlayFacts" => super::managed::setup::capture::overlay_facts(
            js,
            [
                first,
                second,
                third,
                fourth,
                js.get_static(args, "5")?,
                js.get_static(args, "6")?,
                js.get_static(args, "7")?,
            ],
        ),
        "codeMode" => code_mode::configure(js, [first, second, third, fourth]),
        _ => Err(js.error("TypeError", "Unknown agent session setup operation")),
    }
}

fn sections<J: Js>(js: J, [definition, options, capture]: [J::Value; 3]) -> JsResult<J> {
    let mut sections = Handles::new(js)?;
    let indexes = run(
        js,
        (crate::agent_definition::policy, "sessionContext", &Value::Null),
        |effect, _| {
            let source = if effect == "overrides" { &options } else { &definition };
            let captured = js.invoke(&capture, &js.undefined(), &[js.get_static(source, "contextSections")?])?;
            if js.nullish(&captured) {
                return Ok(Value::Null);
            }
            let mut output = Vec::new();
            let length = js.get_static(&captured, "length")?;
            let mut index = 0_u32;
            while f64::from(index) < js.numeric(&length).unwrap_or_default() {
                output.push(section_fact(js, &captured, index, &mut sections)?);
                index += 1;
            }
            Ok(json!(output))
        },
    )?;
    if indexes.is_null() {
        return Ok(js.undefined());
    }
    let resolved = indexes
        .as_array()
        .into_iter()
        .flatten()
        .map(|id| sections.get(id))
        .collect::<Vec<_>>();
    freeze(js, js.array(&resolved)?)
}

fn section_fact<J: Js>(js: J, captured: &J::Value, index: u32, handles: &mut Handles<J>) -> JsResult<J, Value> {
    let Some(section) = js.indexed(captured, index)? else {
        return Ok(Value::Null);
    };
    Ok(json!({"id": text(js, js.get_static(&section, "id")?)?, "handle": handles.put(section)?}))
}

fn sources<J: Js>(js: J, definition: &J::Value, options: &J::Value) -> JsResult<J> {
    let mut result = Vec::new();
    extend(js, &mut result, &js.get_static(definition, "skills")?)?;
    let more = js.get_static(options, "skills")?;
    if !js.nullish(&more) {
        extend(js, &mut result, &more)?;
    }
    js.array(&result)
}

fn extend<J: Js>(js: J, result: &mut Vec<J::Value>, source: &J::Value) -> JsResult<J, ()> {
    iterable::for_each(js, source, |value| {
        result.push(value);
        Ok(())
    })
}

pub(super) fn join<J: Js>(js: J, first: J::Value, second: J::Value) -> JsResult<J> {
    let mut result = Vec::new();
    extend(js, &mut result, &first)?;
    if !js.nullish(&second) {
        extend(js, &mut result, &second)?;
    }
    js.array(&result)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn skill_catalog<J: Js>(
    js: J,
    [sources, definition, options, keys]: [J::Value; 4],
    constructor: J::Value,
) -> JsResult<J> {
    let mut entries = Vec::new();
    for pair in js.elements(&keys)? {
        let field = js.get_static(&pair, "1")?;
        let name = js.text(&field).unwrap_or_default();
        let value = match name.as_str() {
            "skillIds" => js.get(&definition, &name)?,
            "maxSkills" | "maxDiscoveryBytes" => js.get(&js.get_static(&definition, "skillOptions")?, &name)?,
            _ => js.call_static(&js.global_value("Reflect")?, "get", &[options.clone(), field])?,
        };
        if !js.is_undefined(&value) {
            entries.push(js.array(&[js.get_static(&pair, "0")?, value])?);
        }
    }
    let config = js.call_static(&js.global_value("Object")?, "fromEntries", &[js.array(&entries)?])?;
    js.construct(&constructor, &[sources, config])
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn team<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let team = js.get_static(options, "team")?;
    let mut handles = Handles::new(js)?;
    let mut output = js.undefined();
    run(
        js,
        (crate::agent_definition::policy, "sessionTeamAttachment", &Value::Null),
        |effect, input| match effect {
            "hasTeam" => Ok(json!(!js.is_undefined(&team))),
            "field" => handles.optional(at(js, &team, input)?),
            _ => {
                output = fields(js, input, |slot| handles.get(slot))?;
                Ok(Value::Null)
            }
        },
    )?;
    Ok(output)
}
