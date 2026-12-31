use super::{Js, JsResult, overlay};
use crate::{
    agent_mode::answer::marker,
    io::bridge::policy::Fault,
    js_glue::text_units::{MARKER_CONTAINS, MARKER_NONEMPTY_PREFIX, MARKER_PREFIX, matches_marker, strip_marker},
    mode,
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let first = js.get(args, "1")?;
    let second = js.get(args, "2")?;
    let run = Marker { js, hooks };
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("soleText") => sole_text(js, &first),
        Some("prefix") => Ok(js.boolean(matches_marker(js, &first, MARKER_PREFIX)?)),
        Some("fallback") => run.fallback(&first),
        Some("exact") => {
            let resolved = js.get(&second, "resolvedMarkerAnswer")?;
            let text = if js.nullish(&resolved) {
                run.fallback(&second)?
            } else {
                resolved
            };
            overlay(js, first, &[("text", text)])
        }
        Some("outcome") => run.outcome(first, &second),
        Some("message") => run.message(first, second),
        Some("latest") => latest(js, &first),
        Some("restore") => run.restore(&first, second, js.truthy(&js.get(args, "3")?)),
        Some("changed") => run.task_changed(&first, second),
        Some("invalidate") => run.invalidate(&first, &second),
        _ => Err(js.error("TypeError", "Unknown answer marker operation")),
    }
}

fn sole_text<J: Js>(js: J, list: &J::Value) -> JsResult<J> {
    let visible = js.function(move |[block, _, _]| Ok(js.boolean(!is_type(js, &block, marker::HIDDEN)?)))?;
    let said = js.call(list, "filter", &[visible])?;
    let is_text = js.function(move |[block, _, _]| Ok(js.boolean(is_type(js, &block, marker::VISIBLE)?)))?;
    if !marker::only_text(js.truthy(&js.get(&said, "length")?), || -> JsResult<J, bool> {
        Ok(js.truthy(&js.call(&said, "every", &[is_text])?))
    })? {
        return Ok(js.undefined());
    }
    let text = js.function(move |[block, _, _]| {
        if is_type(js, &block, marker::VISIBLE)? {
            js.get(&block, "text")
        } else {
            Ok(js.string(""))
        }
    })?;
    js.call(&js.call(&said, "map", &[text])?, "join", &[js.string("")])
}

fn is_type<J: Js>(js: J, block: &J::Value, kind: &str) -> JsResult<J, bool> {
    Ok(js.equal(&js.get(block, "type")?, &js.string(kind)))
}

fn latest<J: Js>(js: J, history: &J::Value) -> JsResult<J> {
    let entries = js.call(history, "entries", &[])?;
    let list = js.call(&js.global_value("Array")?, "from", &[entries])?;
    js.call(&list, "reverse", &[])?;
    let assistant = js.function(move |[entry, _, _]| {
        Ok(js.boolean(js.equal(
            &js.get(&js.get(&entry, "event")?, "kind")?,
            &js.string(marker::ASSISTANT),
        )))
    })?;
    js.call(&list, "find", &[assistant])
}

struct Marker<'a, J: Js> {
    js: J,
    hooks: &'a J::Value,
}

impl<J: Js> Marker<'_, J> {
    fn plan(&self, operation: &str, mut effect: impl FnMut(&str) -> JsResult<J, Value>) -> JsResult<J, Value> {
        let mut error = None;
        let result = mode::dispatch(operation, &Value::Null, &mut |kind, _| {
            effect(kind).map_err(|thrown| {
                error = Some(thrown);
                Fault {
                    handle: Some(0),
                    ..Fault::new("Error", "Draft host effect failed")
                }
            })
        });
        result.map_err(|fault| error.unwrap_or_else(|| self.js.error(fault.name, &fault.message)))
    }

    fn fact(&self, state: &J::Value, key: &str) -> JsResult<J, Value> {
        let js = self.js;
        if matches!(key, "markerReply" | "markerCut") {
            Ok(json!(js.truthy(&js.get(state, key)?)))
        } else {
            Ok(json!(!js.is_undefined(&js.get(state, "completion")?)))
        }
    }

    fn draft(&self, state: &J::Value) -> JsResult<J> {
        let value = self.js.get(state, "draftAnswer")?;
        Ok(if self.js.nullish(&value) {
            self.js.string("")
        } else {
            value
        })
    }

    fn fallback(&self, state: &J::Value) -> JsResult<J> {
        let result = self.plan("modeFallbackDraft", |key| self.fact(state, key))?;
        if result == "draft" {
            self.draft(state)
        } else {
            Ok(self.js.string(""))
        }
    }

    fn outcome(&self, outcome: J::Value, state: &J::Value) -> JsResult<J> {
        let js = self.js;
        let mut resolved = js.undefined();
        let action = self.plan("modeReconcileDraft", |key| match key {
            "text" => Ok(json!(js.text(&js.get(&outcome, "text")?))),
            "hasResolved" => {
                resolved = js.get(state, "resolvedMarkerAnswer")?;
                Ok(json!(!js.nullish(&resolved)))
            }
            _ => self.fact(state, key),
        })?;
        let text = match action.as_str() {
            Some("strip") => strip_marker(js, js.get(&outcome, "text")?, true)?,
            Some("draft") => self.draft(state)?,
            Some("resolved") => resolved,
            Some("empty") => js.string(""),
            _ => return Ok(outcome),
        };
        overlay(js, outcome, &[("text", text)])
    }

    fn message(&self, answer: J::Value, content: J::Value) -> JsResult<J> {
        let js = self.js;
        let plan = marker::answer(js.equal(&answer, &js.string("")));
        let text = js.record(&[
            ("type", js.string(plan.block)),
            ("text", answer.clone()),
            ("phase", js.string(plan.phase)),
        ])?;
        let blocks = if js.is_undefined(&content) {
            js.array(&[text])?
        } else {
            let keep = plan.retained;
            let reasoning = js.function(move |[block, _, _]| Ok(js.boolean(is_type(js, &block, keep)?)))?;
            let filtered = js.call(&content, "filter", &[reasoning])?;
            let blocks = js.call(&js.global_value("Array")?, "from", &[filtered])?;
            js.call(&blocks, "push", &[text])?;
            blocks
        };
        let source = js.record(&[("kind", js.string(plan.source)), ("producer", js.string(plan.producer))])?;
        let input = js.record(&[("role", js.string(plan.role)), ("content", blocks), ("source", source)])?;
        js.call(self.hooks, "createMessage", &[input])
    }

    fn restore(&self, history: &J::Value, replacement: J::Value, cut: bool) -> JsResult<J> {
        let js = self.js;
        let target = latest(js, history)?;
        let event = js.opt_get(&target, "event")?;
        let assistant = js.equal(&js.opt_get(&event, "kind")?, &js.string(marker::ASSISTANT));
        let operation = marker::replace_history(
            assistant,
            cut,
            || self.visible_text(&target),
            |text, test| {
                let kind = match test {
                    marker::HistoryMatch::Full => MARKER_CONTAINS,
                    marker::HistoryMatch::Partial => MARKER_NONEMPTY_PREFIX,
                };
                matches_marker(js, text, kind)
            },
        )?;
        if let Some(op) = operation {
            let event = js.record(&[("kind", js.string(marker::ASSISTANT)), ("message", replacement)])?;
            let replace = js.record(&[
                ("op", js.string(op)),
                ("from", js.get(&target, "seq")?),
                ("to", js.get(&target, "seq")?),
            ])?;
            js.call(history, "append", &[event, replace])?;
        }
        Ok(js.undefined())
    }

    fn visible_text(&self, target: &J::Value) -> JsResult<J> {
        let js = self.js;
        let blocks = js.get(&js.get(&js.get(target, "event")?, "message")?, "content")?;
        let visible = js.function(move |[block, _, _]| {
            if is_type(js, &block, marker::VISIBLE)? {
                js.array(&[js.get(&block, "text")?])
            } else {
                js.array(&[])
            }
        })?;
        let parts = js.call(&blocks, "flatMap", &[visible])?;
        js.call(&parts, "join", &[js.string("")])
    }

    fn task_changed(&self, history: &J::Value, seq: J::Value) -> JsResult<J> {
        let js = self.js;
        let entries = js.get(history, "entries")?;
        let cutoff = if js.nullish(&seq) { js.number(0.0) } else { seq };
        if js.equal(&entries, &js.get(self.hooks, "canonicalHistoryEntries")?) && self.canonical_array()? {
            let indexed = js.call(self.hooks, "indexedTaskChange", &[history.clone(), cutoff.clone()])?;
            if !js.nullish(&indexed) {
                return Ok(indexed);
            }
        }
        let entries = js.invoke(&entries, history, &[])?;
        let scoped = js.call(&entries, "slice", &[cutoff])?;
        let check = js.function(move |[entry, _, _]| task_source(js, &entry))?;
        js.call(&scoped, "some", &[check])
    }

    fn canonical_array(&self) -> JsResult<J, bool> {
        let js = self.js;
        let array = js.global_value("Array")?;
        let prototype = js.get(&array, "prototype")?;
        for (key, initial) in [
            ("slice", "historySlice"),
            ("some", "historySome"),
            ("includes", "sourceIncludes"),
        ] {
            if !js.equal(&js.get(&prototype, key)?, &js.get(self.hooks, initial)?) {
                return Ok(false);
            }
        }
        if !js.truthy(&js.call(self.hooks, "usesRawHistorySnapshots", &[])?) {
            return Ok(false);
        }
        // Read the live own species descriptor on the verified constructor.
        let constructor = js.get(&prototype, "constructor")?;
        if !js.equal(&constructor, &array) {
            return Ok(false);
        }
        let species = js.get(&js.global_value("Symbol")?, "species")?;
        let descriptor = js.call(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[constructor, species],
        )?;
        Ok(js.equal(&js.opt_get(&descriptor, "get")?, &js.get(self.hooks, "arraySpecies")?))
    }

    fn invalidate(&self, state: &J::Value, history: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.plan("modeInvalidateDraft", |key| {
            match key {
                "hasCompletion" => return self.fact(state, key),
                "hasDraft" => return Ok(json!(!js.is_undefined(&js.get(state, "draftAnswer")?))),
                "completionChanged" => {
                    return Ok(json!(
                        js.truthy(&self.task_changed(history, js.get(state, "completionSeq")?)?)
                    ));
                }
                "draftChanged" => {
                    return Ok(json!(
                        js.truthy(&self.task_changed(history, js.get(state, "draftSeq")?)?)
                    ));
                }
                "clearCompletion" => {
                    js.set(state, "completion", &js.undefined())?;
                    js.set(state, "completionInvalidated", &js.string("input"))?;
                }
                _ => {
                    js.set(state, "draftAnswer", &js.undefined())?;
                    js.set(state, "draftSeq", &js.undefined())?;
                }
            }
            Ok(Value::Null)
        })?;
        Ok(js.undefined())
    }
}

fn task_source<J: Js>(js: J, entry: &J::Value) -> JsResult<J> {
    let event = js.get(entry, "event")?;
    let user = js.equal(&js.get(&event, "kind")?, &js.string("user"));
    let hit = marker::objective(user, |names| {
        let event = js.get(entry, "event")?;
        let kind = js.get(&js.get(&js.get(&event, "message")?, "source")?, "kind")?;
        let sources = js.array(&names.map(|name| js.string(name)))?;
        js.call(&sources, "includes", &[kind])
    })?;
    Ok(hit.unwrap_or_else(|| js.boolean(false)))
}
