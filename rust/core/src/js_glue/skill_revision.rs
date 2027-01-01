use super::{Js, JsResult, Type};
use crate::skill::revision::{Reference, RevisionSource, Version};
use crate::{skill, skill_activation::skill_locator_revisions_equal};
use serde_json::{Value, json};

type Pair<J> = [<J as Js>::Value; 2];

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get_static(args, "0")?;
    let set = js.get_static(args, "1")?;
    let left = js.get_static(args, "2")?;
    if js.equal(&operation, &js.string("mark")) {
        if js.type_of(&left) == Type::Object {
            js.call_static(&set, "add", std::slice::from_ref(&left))?;
        }
        return Ok(left);
    }
    let right = js.get_static(args, "3")?;
    if js.equal(&operation, &js.string("captured")) {
        return captured(js, &set, [left, right]);
    }
    let resource = js.get_static(args, "4")?;
    Ok(js.boolean(catalog(js, &set, [left, right], &resource)?))
}

fn catalog<J: Js>(js: J, set: &J::Value, entries: Pair<J>, resource: &J::Value) -> JsResult<J, bool> {
    let pair = version(js, &entries, resource)?;
    pair.unchanged(
        |(plugin, locators)| {
            if plugin {
                let result = captured(js, set, locators.clone())?;
                if !js.is_undefined(&result) {
                    return Ok(js.truthy(&result));
                }
            }
            revision(js, locators)
        },
        |metadata| revision(js, metadata),
    )
}

type Revisions<J> = Version<(bool, Pair<J>), Pair<J>>;

fn version<J: Js>(js: J, entries: &Pair<J>, resource: &J::Value) -> JsResult<J, Revisions<J>> {
    let [left, right] = entries;
    let direct = js.get_static(left, "direct")?;
    if !js.is_undefined(&direct) || !js.is_undefined(&js.get_static(right, "direct")?) {
        return Ok(Version::Direct(equal(js, &values(js, entries, "direct")?)));
    }
    if !equal(js, &values(js, entries, "provider")?) {
        return Ok(Version::OtherOwner);
    }
    if !js.is_undefined(&js.get_static(left, "runtimeProvider")?)
        || !js.is_undefined(&js.get_static(right, "runtimeProvider")?)
    {
        return plugin(js, entries);
    }
    let same = summary(js, &values(js, entries, "summary")?, resource)?;
    let [a, b] = values(js, entries, "candidate")?;
    if js.is_undefined(&a) || js.is_undefined(&b) {
        return Ok(Version::Direct(same && js.equal(&a, &b)));
    }
    let pair = [a, b];
    Ok(Version::Legacy {
        summary: same,
        candidate: RevisionSource {
            path: equal(js, &values(js, &pair, "path")?),
            locator: (false, values(js, &pair, "locator")?),
            metadata: values(js, &pair, "metadata")?,
        },
    })
}

fn plugin<J: Js>(js: J, entries: &Pair<J>) -> JsResult<J, Revisions<J>> {
    if !equal(js, &values(js, entries, "runtimeProvider")?) {
        return Ok(Version::OtherOwner);
    }
    let [left, right] = entries;
    let same = |key| -> JsResult<J, bool> {
        let l = js.opt_get_static(&js.get_static(left, "reference")?, key)?;
        let r = js.opt_get_static(&js.get_static(right, "reference")?, key)?;
        Ok(js.equal(&l, &r))
    };
    let reference = Reference {
        id: same("id")?,
        source: same("source")?,
        provider: same("provider")?,
        revision: same("catalogRevision")?,
    };
    let [left, right] = values(js, entries, "reference")?;
    let locators = [
        js.opt_get_static(&left, "locator")?,
        js.opt_get_static(&right, "locator")?,
    ];
    Ok(Version::Plugin {
        reference,
        locator: (true, locators),
    })
}

fn summary<J: Js>(js: J, summaries: &Pair<J>, resource: &J::Value) -> JsResult<J, bool> {
    for key in ["id", "name", "description", "whenToUse", "source", "provider"] {
        if !equal(js, &values(js, summaries, key)?) {
            return Ok(false);
        }
    }
    let [left, right] = summaries;
    for flag in ["modelInvocable", "userInvocable"] {
        let l = js.get_static(&js.get_static(left, "invocation")?, flag)?;
        let r = js.get_static(&js.get_static(right, "invocation")?, flag)?;
        if !js.equal(&l, &r) {
            return Ok(false);
        }
    }
    Ok(js.truthy(&js.invoke(resource, &js.undefined(), summaries)?))
}

fn revision<J: Js>(js: J, pair: Pair<J>) -> JsResult<J, bool> {
    let mut pairs = vec![pair];
    let seen = js.new_instance("WeakMap", &[])?;
    let mut errors = Vec::new();
    let result = skill::dispatch("revisionEqual", &Value::Null, &mut |effect, value| {
        visit(js, &seen, &mut pairs, (effect, &value)).map_err(|error| {
            let handle = errors.len();
            errors.push(error);
            json!({"handle":handle})
        })
    });
    for error in errors {
        js.caught(error)?;
    }
    Ok(result.is_ok_and(|value| value == true))
}

fn visit<J: Js>(
    js: J,
    seen: &J::Value,
    pairs: &mut Vec<Pair<J>>,
    (effect, value): (&str, &Value),
) -> JsResult<J, Value> {
    let index = value.as_u64().and_then(|index| usize::try_from(index).ok());
    let pair = index
        .and_then(|index| pairs.get(index))
        .ok_or_else(|| js.error("TypeError", "Unknown revision pair"))?;
    let [left, right] = pair;
    let objects = js.type_of(left) == Type::Object && js.type_of(right) == Type::Object;
    if effect == "compare" {
        let result = if same_value(js, pair)? {
            "equal"
        } else if objects {
            "object"
        } else {
            "different"
        };
        return Ok(json!(result));
    }
    if !objects {
        return Ok(Value::Null);
    }
    if already_compared(js, seen, pair)? {
        return Ok(json!([]));
    }
    let Some(children) = children(js, pair)? else {
        return Ok(Value::Null);
    };
    let start = pairs.len();
    pairs.extend(children);
    Ok(json!((start..pairs.len()).collect::<Vec<_>>()))
}

fn already_compared<J: Js>(js: J, seen: &J::Value, [left, right]: &Pair<J>) -> JsResult<J, bool> {
    let matches = js.call_static(seen, "get", std::slice::from_ref(left))?;
    let matches = if js.is_undefined(&matches) {
        let matches = js.new_instance("WeakSet", &[])?;
        js.call_static(seen, "set", &[left.clone(), matches.clone()])?;
        matches
    } else {
        if js.truthy(&js.call_static(&matches, "has", std::slice::from_ref(right))?) {
            return Ok(true);
        }
        matches
    };
    js.call_static(&matches, "add", std::slice::from_ref(right))?;
    Ok(false)
}

fn children<J: Js>(js: J, pair: &Pair<J>) -> JsResult<J, Option<Vec<Pair<J>>>> {
    let [left, right] = pair;
    let left_array = js.is_array(left)?;
    if left_array || js.is_array(right)? {
        let lengths = values(js, pair, "length")?;
        if !left_array || !js.is_array(right)? || !equal(js, &lengths) {
            return Ok(None);
        }
        return array_children(js, pair).map(Some);
    }
    let object = js.global_value("Object")?;
    let l = js.call_static(&object, "getPrototypeOf", std::slice::from_ref(left))?;
    let r = js.call_static(&object, "getPrototypeOf", std::slice::from_ref(right))?;
    if !js.equal(&l, &r) || (!js.nullish(&l) && !js.equal(&l, &js.get_static(&object, "prototype")?)) {
        return Ok(None);
    }
    let left_keys = keys(js, left)?;
    let right_keys = keys(js, right)?;
    if left_keys.len() != right_keys.len() || left_keys.iter().zip(&right_keys).any(|(l, r)| !js.equal(l, r)) {
        return Ok(None);
    }
    let reflect = js.global_value("Reflect")?;
    left_keys
        .into_iter()
        .map(|key| {
            Ok([
                js.call_static(&reflect, "get", &[left.clone(), key.clone()])?,
                js.call_static(&reflect, "get", &[right.clone(), key])?,
            ])
        })
        .collect::<JsResult<J, Vec<_>>>()
        .map(Some)
}

fn array_children<J: Js>(js: J, [left, right]: &Pair<J>) -> JsResult<J, Vec<Pair<J>>> {
    let mut index = 0_u32;
    let mut values = Vec::new();
    while f64::from(index) < js.numeric(&js.get_static(left, "length")?).unwrap_or_default() {
        let key = index.to_string();
        values.push([js.get(left, &key)?, js.get(right, &key)?]);
        index += 1;
    }
    Ok(values)
}

fn captured<J: Js>(js: J, set: &J::Value, pair: Pair<J>) -> JsResult<J> {
    if same_value(js, &pair)? {
        return Ok(js.boolean(true));
    }
    let [left, right] = pair;
    if !is_captured(js, set, &left)? || !is_captured(js, set, &right)? {
        return Ok(js.undefined());
    }
    let result = (|| -> JsResult<J, bool> {
        let mut words = Vec::new();
        let strings = js.new_instance("Map", &[])?;
        encode(js, &mut words, &strings, &left)?;
        let split = words.len();
        encode(js, &mut words, &strings, &right)?;
        Ok(skill_locator_revisions_equal(&words, split))
    })();
    match result {
        Ok(value) => Ok(js.boolean(value)),
        Err(error) => {
            js.caught(error)?;
            Ok(js.boolean(false))
        }
    }
}

fn is_captured<J: Js>(js: J, set: &J::Value, value: &J::Value) -> JsResult<J, bool> {
    match js.type_of(value) {
        Type::Undefined => Ok(false),
        Type::Object => Ok(js.truthy(&js.call_static(set, "has", std::slice::from_ref(value))?)),
        _ => Ok(true),
    }
}

fn encode<J: Js>(js: J, words: &mut Vec<f64>, strings: &J::Value, value: &J::Value) -> JsResult<J, ()> {
    let scalar = match js.type_of(value) {
        Type::Null => Some([0.0, 0.0]),
        Type::Boolean => Some([1.0, f64::from(js.truthy(value))]),
        Type::Number => Some([2.0, js.numeric(value).unwrap_or_default()]),
        Type::String => Some([3.0, string_id(js, strings, value.clone())?]),
        _ => None,
    };
    if let Some(scalar) = scalar {
        words.extend(scalar);
        return Ok(());
    }
    if js.is_array(value)? {
        let length = js.numeric(&js.get_static(value, "length")?).unwrap_or_default();
        words.extend([4.0, length]);
        let mut index = 0_u32;
        while f64::from(index) < js.numeric(&js.get_static(value, "length")?).unwrap_or_default() {
            let child = js.get(value, &index.to_string())?;
            encode(js, words, strings, &child)?;
            index += 1;
        }
    } else {
        encode_record(js, words, strings, value)?;
    }
    Ok(())
}

fn encode_record<J: Js>(js: J, words: &mut Vec<f64>, strings: &J::Value, value: &J::Value) -> JsResult<J, ()> {
    let keys = keys(js, value)?;
    words.extend([5.0, f64::from(u32::try_from(keys.len()).unwrap_or(u32::MAX))]);
    let reflect = js.global_value("Reflect")?;
    for key in keys {
        words.extend([6.0, string_id(js, strings, key.clone())?]);
        let child = js.call_static(&reflect, "get", &[value.clone(), key])?;
        encode(js, words, strings, &child)?;
    }
    Ok(())
}

fn string_id<J: Js>(js: J, strings: &J::Value, text: J::Value) -> JsResult<J, f64> {
    let current = js.call_static(strings, "get", std::slice::from_ref(&text))?;
    if let Some(id) = js.numeric(&current) {
        return Ok(id);
    }
    let id = js.get_static(strings, "size")?;
    js.call_static(strings, "set", &[text, id.clone()])?;
    Ok(js.numeric(&id).unwrap_or_default())
}

fn keys<J: Js>(js: J, value: &J::Value) -> JsResult<J, Vec<J::Value>> {
    let keys = js.call_static(&js.global_value("Object")?, "keys", std::slice::from_ref(value))?;
    js.elements(&js.call_static(&keys, "sort", &[])?)
}

fn values<J: Js>(js: J, [left, right]: &Pair<J>, key: &'static str) -> JsResult<J, Pair<J>> {
    Ok([js.get_static(left, key)?, js.get_static(right, key)?])
}

fn same_value<J: Js>(js: J, pair: &Pair<J>) -> JsResult<J, bool> {
    Ok(js.truthy(&js.call_static(&js.global_value("Object")?, "is", pair)?))
}

fn equal<J: Js>(js: J, [left, right]: &Pair<J>) -> bool {
    js.equal(left, right)
}
