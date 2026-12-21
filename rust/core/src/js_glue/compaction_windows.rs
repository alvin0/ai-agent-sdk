mod content;
pub(super) use content::sanitize;
pub(super) use prune::plan as prune;
mod prune;

use super::{Js, JsResult, Type};
use crate::memory::plan_compaction_replay;

type Leaves<J> = Vec<(<J as Js>::Value, f64, f64)>;
const MARKER: &str = "\n…[truncated for compaction]…\n";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let value = js.get_static(args, "1")?;
    let max = js.get_static(args, "2")?;
    let budget = js.get_static(args, "3")?;
    let options = js.get_static(args, "4")?;
    match method.as_str() {
        "budget" => {
            let budget = js.record(&[("remaining", value)])?;
            js.call_static(&options, "add", std::slice::from_ref(&budget))?;
            Ok(budget)
        }
        "sanitize" => sanitize(js, value, (max, budget), options),
        "prune" => prune(js, &value, &max),
        "text" | "arguments" => {
            let kind = if method == "text" { 0.0 } else { 1.0 };
            single(js, kind, value, (&max, &budget))
        }
        _ => Err(js.error("TypeError", "Unknown compaction window operation")),
    }
}

struct Replay<J: Js> {
    js: J,
    max: J::Value,
    budget: J::Value,
    batch: bool,
    leaves: Leaves<J>,
}

impl<J: Js> Replay<J> {
    fn leaf(&mut self, kind: f64, leaf: J::Value, value: J::Value) -> JsResult<J> {
        let js = self.js;
        if self.batch && js.type_of(&value) == Type::String {
            let length = js.string_units(&value).unwrap_or_default();
            self.leaves.push((leaf.clone(), kind, length));
        } else {
            self.finish()?;
            self.batch = false;
            let updated = single(js, kind, value, (&self.max, &self.budget))?;
            js.set(&leaf, field(kind), &updated)?;
        }
        Ok(leaf)
    }

    fn text(&mut self, value: J::Value) -> JsResult<J> {
        let leaf = self
            .js
            .record(&[("type", self.js.string("text")), ("text", value.clone())])?;
        self.leaf(0.0, leaf, value)
    }

    fn finish(&mut self) -> JsResult<J, ()> {
        if self.leaves.is_empty() {
            return Ok(());
        }
        let js = self.js;
        let remaining = number(js, &js.get_static(&self.budget, "remaining")?);
        let facts: Vec<_> = self
            .leaves
            .iter()
            .flat_map(|(_, kind, length)| [*kind, *length])
            .collect();
        let (remaining, windows) = replay_plan(js, number(js, &self.max), remaining, &facts)?;
        for ((leaf, kind, _), window) in self.leaves.drain(..).zip(windows) {
            let key = field(kind);
            if window.kind != 0.0 {
                let value = apply(js, js.get_static(&leaf, key)?, window)?;
                js.set(&leaf, key, &value)?;
            }
        }
        js.set(&self.budget, "remaining", &js.number(remaining))
    }
}

fn field(kind: f64) -> &'static str {
    if kind == 0.0 { "text" } else { "arguments" }
}

fn single<J: Js>(js: J, kind: f64, value: J::Value, (max, budget): (&J::Value, &J::Value)) -> JsResult<J> {
    let length = number(js, &js.get_static(&value, "length")?);
    let raw = number(js, &js.get_static(budget, "remaining")?);
    let remaining = normalized(raw);
    let (next, plan) = replay_plan(js, normalized(number(js, max)), remaining, &[kind, length])?;
    let window = plan
        .first()
        .copied()
        .ok_or_else(|| js.error("Error", "Missing compaction window"))?;
    if window.kind != 4.0 {
        let previous = number(js, &js.get_static(budget, "remaining")?);
        js.set(budget, "remaining", &js.number(previous - (remaining - next)))?;
    }
    apply(js, value, window)
}

fn normalized(value: f64) -> f64 {
    if value.is_nan() { value } else { value.trunc().max(0.0) }
}

#[derive(Clone, Copy)]
struct Window {
    kind: f64,
    head: f64,
    tail: f64,
}

fn replay_plan<J: Js>(js: J, max: f64, remaining: f64, facts: &[f64]) -> JsResult<J, (f64, Vec<Window>)> {
    let plan = plan_compaction_replay(max, remaining, facts).map_err(|error| js.error("Error", &error.to_string()))?;
    let (remaining, rest) = plan
        .split_first()
        .ok_or_else(|| js.error("Error", "Missing compaction budget"))?;
    Ok((*remaining, windows(rest)))
}

fn windows(data: &[f64]) -> Vec<Window> {
    data.as_chunks::<3>()
        .0
        .iter()
        .map(|&[kind, head, tail]| Window { kind, head, tail })
        .collect()
}

fn apply<J: Js>(js: J, value: J::Value, window: Window) -> JsResult<J> {
    match window.kind {
        1.0 | 2.0 => slice(js, &value, window, MARKER),
        3.0 => Ok(js.string("{\"_compacted\":true}")),
        4.0 => Ok(js.string("{}")),
        _ => Ok(value),
    }
}

fn slice<J: Js>(js: J, text: &J::Value, window: Window, marker: &str) -> JsResult<J> {
    let prefix = js.call_static(text, "slice", &[js.number(0.0), js.number(window.head)])?;
    if window.kind == 1.0 {
        return Ok(prefix);
    }
    let length = number(js, &js.get_static(text, "length")?);
    let tail = js.call_static(text, "slice", &[js.number(length - window.tail)])?;
    js.call_static(&prefix, "concat", &[js.string(marker), tail])
}

fn number<J: Js>(js: J, value: &J::Value) -> f64 {
    js.numeric(value).unwrap_or(f64::NAN)
}
