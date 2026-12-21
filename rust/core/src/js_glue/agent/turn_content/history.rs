use super::{Js, JsResult, at, image, length, overlay, policy};
use crate::{agent_loop::content::IMAGE_OMITTED_TEXT, js_glue::Type};
use serde_json::{Value, json};
use std::cell::Cell;

pub(super) fn deduplicate<J: Js>(js: J, blocks: &J::Value, history: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let read = js.get(history, "entries")?;
    let indexed = if js.equal(&read, &js.get(hooks, "canonicalHistoryEntries")?) {
        js.call(hooks, "assistantIdSnapshot", std::slice::from_ref(history))?
    } else {
        js.undefined()
    };
    let mut ids = ContentIds {
        map: js.new_instance("Map", &[])?,
        names: Vec::new(),
    };
    let mut retained = Vec::new();
    let mut current = js.undefined();
    let result = policy(
        js,
        "turnContentDedup",
        json!(length(js, blocks)?),
        |kind, value| match kind {
            "seed" => {
                if !js.is_undefined(&indexed) {
                    return Ok(json!([]));
                }
                let ids = seed_ids(js, js.invoke(&read, history, &[])?, |id| ids.put(js, id))?;
                Ok(json!(ids))
            }
            "indexed" => {
                if js.is_undefined(&indexed) {
                    return Ok(Value::Null);
                }
                let id = ids.get(js, &value);
                Ok(json!(js.truthy(&js.invoke(&indexed, &js.undefined(), &[id])?)))
            }
            "isStringCall" => {
                current = at(js, blocks, &value)?;
                retained.push(current.clone());
                Ok(json!(
                    matches(js, &current, "type", "tool-call")? && js.type_of(&js.get(&current, "id")?) == Type::String
                ))
            }
            _ => {
                let id = js.get(&current, "id")?;
                let id = if js.numeric(&id) == Some(0.0) {
                    js.number(0.0)
                } else {
                    id
                };
                ids.put(js, id)
            }
        },
    )?;
    projection(js, blocks, &result, (&retained, &ids.names))
}

struct ContentIds<J: Js> {
    map: J::Value,
    names: Vec<J::Value>,
}

impl<J: Js> ContentIds<J> {
    fn get(&self, js: J, slot: &Value) -> J::Value {
        slot.as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.names.get(index))
            .cloned()
            .unwrap_or_else(|| js.undefined())
    }

    fn put(&mut self, js: J, name: J::Value) -> JsResult<J, Value> {
        let slot = self.names.len();
        // The original handle table distinguishes a stored negative zero from a positive zero.
        if !js
            .numeric(&name)
            .is_some_and(|value| value == 0.0 && value.is_sign_negative())
        {
            let previous = js.call(&self.map, "get", std::slice::from_ref(&name))?;
            if let Some(slot) = js.text(&previous).and_then(|slot| slot.parse::<usize>().ok()) {
                return Ok(json!(slot));
            }
            js.call(&self.map, "set", &[name.clone(), js.string(&slot.to_string())])?;
        }
        self.names.push(name);
        Ok(json!(slot))
    }
}

fn projection<J: Js>(
    js: J,
    blocks: &J::Value,
    result: &Value,
    (retained, names): (&[J::Value], &[J::Value]),
) -> JsResult<J> {
    let select = |key: &str, slots: &[J::Value]| {
        result
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|index| {
                index
                    .as_u64()
                    .and_then(|index| usize::try_from(index).ok())
                    .and_then(|index| slots.get(index))
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    let dropped = select("dropped", names);
    let blocks = if dropped.is_empty() {
        blocks.clone()
    } else {
        js.array(&select("kept", retained))?
    };
    js.record(&[("blocks", blocks), ("dropped", js.array(&dropped)?)])
}

fn seed_ids<J: Js>(
    js: J,
    entries: J::Value,
    mut put: impl FnMut(J::Value) -> JsResult<J, Value>,
) -> JsResult<J, Vec<Value>> {
    let mut seed = Vec::new();
    for entry in js.elements(&entries)? {
        let event = js.get(&entry, "event")?;
        if !matches(js, &event, "kind", "assistant")? {
            continue;
        }
        for block in js.elements(&js.get(&js.get(&event, "message")?, "content")?)? {
            if matches(js, &block, "type", "tool-call")? {
                seed.push(put(js.get(&block, "id")?)?);
            }
        }
    }
    Ok(seed)
}

pub(super) fn recent<J: Js>(js: J, history: &J::Value) -> JsResult<J> {
    let entries = js.call(history, "entries", &[])?;
    let mut ids = std::collections::HashMap::new();
    let slots = policy(js, "turnContentRecent", json!(length(js, &entries)?), |_, index| {
        let event = js.opt_get(&at(js, &entries, &index)?, "event")?;
        let kind = js.opt_get(&event, "kind")?;
        if js.equal(&kind, &js.string("tool-result")) {
            ids.insert(index.as_u64().unwrap_or_default(), js.get(&event, "callId")?);
        }
        if js.equal(&js.opt_get(&event, "kind")?, &js.string("user"))
            && matches(js, &js.get(&js.get(&event, "message")?, "source")?, "kind", "user")?
        {
            return Ok(json!("human"));
        }
        Ok(json!(js.text(&js.opt_get(&event, "kind")?)))
    })?;
    let ids = slots
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|index| ids.get(&index.as_u64()?))
        .cloned()
        .collect::<Vec<_>>();
    js.call(&js.global_value("Object")?, "freeze", &[js.array(&ids)?])
}

pub(super) fn record<J: Js>(js: J, history: &J::Value, entry: J::Value, surface: J::Value) -> JsResult<J> {
    let original = match js.call(history, "append", &[entry.clone(), surface.clone()]) {
        Ok(_) => return Ok(js.undefined()),
        Err(error) => js.caught(error)?,
    };
    let message = js.get(&entry, "message")?;
    let blocks = js.get(&message, "content")?;
    let omitted = std::rc::Rc::new(Cell::new(0_u32));
    let counter = omitted.clone();
    let map = js.function(move |[block, _, _]| strip_image(js, block, &counter))?;
    let blocks = js.call(&blocks, "map", &[map])?;
    if !js.is_instance(&original, &js.global_value("RangeError")?)? || omitted.get() == 0 {
        return Err(js.throw(original));
    }
    let count = js.get(&entry, "omittedImages")?;
    let count = js.numeric(&count).unwrap_or_default() + f64::from(omitted.get());
    let snapshot = overlay(
        js,
        entry,
        &[
            ("message", overlay(js, message, &[("content", blocks)])?),
            ("omittedImages", js.number(count)),
        ],
    )?;
    js.call(history, "append", &[snapshot, surface])?;
    Ok(js.undefined())
}

fn strip_image<J: Js>(js: J, block: J::Value, omitted: &Cell<u32>) -> JsResult<J> {
    if matches(js, &block, "type", "image")? && inline(js, &block)? {
        omitted.set(omitted.get() + 1);
        return js.record(&[
            ("type", js.string("text")),
            ("phase", js.string("commentary")),
            ("text", js.string(IMAGE_OMITTED_TEXT)),
        ]);
    }
    if !matches(js, &block, "type", "native-tool-call")? {
        return Ok(block);
    }
    let test = js.function(move |[item, _, _]| Ok(js.boolean(inline(js, &item)?)))?;
    if !js.truthy(&js.call(&js.get(&block, "content")?, "some", std::slice::from_ref(&test))?) {
        return Ok(block);
    }
    let filtered = js.call(&js.get(&block, "content")?, "filter", &[test])?;
    let count = js.numeric(&js.get(&filtered, "length")?).unwrap_or_default();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "JavaScript array length"
    )]
    let count = count as u32;
    omitted.set(omitted.get() + count);
    let keep = js.function(move |[item, _, _]| Ok(js.boolean(!inline(js, &item)?)))?;
    let copy = overlay(js, block.clone(), &[])?;
    let retained = js.call(&js.get(&block, "content")?, "filter", &[keep])?;
    js.set(&copy, "content", &retained)?;
    Ok(copy)
}

fn inline<J: Js>(js: J, block: &J::Value) -> JsResult<J, bool> {
    Ok(matches(js, block, "type", "image")? && matches(js, &js.get(block, "source")?, "kind", "base64")?)
}

pub(super) fn answered<J: Js>(js: J, history: &J::Value) -> JsResult<J> {
    let entries = js.call(history, "entries", &[])?;
    let assistant =
        js.function(move |[entry, _, _]| Ok(js.boolean(matches(js, &js.get(&entry, "event")?, "kind", "assistant")?)))?;
    let human = js.function(move |[entry, _, _]| {
        let event = js.get(&entry, "event")?;
        Ok(js.boolean(
            matches(js, &event, "kind", "user")?
                && matches(js, &js.get(&js.get(&event, "message")?, "source")?, "kind", "user")?,
        ))
    })?;
    let assistant = js.call(&entries, "findLast", &[assistant])?;
    let user = js.call(&entries, "findLast", &[human])?;
    let event = js.opt_get(&assistant, "event")?;
    if js.is_undefined(&event) || !matches(js, &event, "kind", "assistant")? {
        return Ok(js.boolean(false));
    }
    let user_seq = if js.is_undefined(&user) {
        None
    } else {
        js.numeric(&js.get(&user, "seq")?)
    };
    let assistant_seq = if js.is_undefined(&user) {
        None
    } else {
        js.numeric(&js.get(&assistant, "seq")?)
    };
    if !js.is_undefined(&user)
        && !assistant_seq
            .zip(user_seq)
            .is_some_and(|(assistant, user)| assistant > user)
    {
        return Ok(js.boolean(false));
    }
    Ok(js.boolean(
        image(js, &js.get(&js.get(&event, "message")?, "content")?)?
            || js
                .numeric(&js.get(&event, "omittedImages")?)
                .is_some_and(|count| count > 0.0),
    ))
}

fn matches<J: Js>(js: J, value: &J::Value, key: &str, expected: &str) -> JsResult<J, bool> {
    Ok(js.equal(&js.get(value, key)?, &js.string(expected)))
}
