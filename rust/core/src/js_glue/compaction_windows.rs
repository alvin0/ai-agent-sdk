mod content;
pub(super) use content::sanitize;
pub(super) use prune::plan as prune;
mod prune;

use super::{Js, JsResult, Type};
use crate::memory::compaction_windows::{Cut, Window, normalized, replay_window};

type Leaves<J> = Vec<(<J as Js>::Value, f64, f64)>;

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
        let mut remaining = remaining;
        for (leaf, kind, length) in self.leaves.drain(..) {
            let window = replay_window(number(js, &self.max), remaining, kind, length)
                .map_err(|error| js.error("Error", &error.to_string()))?;
            remaining -= window.debit().unwrap_or_default();
            let key = field(kind);
            if !matches!(window.cut(), Cut::Keep) {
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
    let window = replay_window(normalized(number(js, max)), remaining, kind, length)
        .map_err(|error| js.error("Error", &error.to_string()))?;
    if let Some(charge) = window.debit() {
        let previous = number(js, &js.get_static(budget, "remaining")?);
        js.set(budget, "remaining", &js.number(previous - charge))?;
    }
    apply(js, value, window)
}

fn apply<J: Js>(js: J, value: J::Value, window: Window) -> JsResult<J> {
    match window.cut() {
        Cut::Keep => Ok(value),
        Cut::Replace(text) => Ok(js.string(text)),
        Cut::Slice { head, suffix } => {
            let prefix = js.call_static(&value, "slice", &[js.number(0.0), js.number(head)])?;
            let Some((marker, tail)) = suffix else {
                return Ok(prefix);
            };
            let length = number(js, &js.get_static(&value, "length")?);
            let tail = js.call_static(&value, "slice", &[js.number(length - tail)])?;
            js.call_static(&prefix, "concat", &[js.string(marker), tail])
        }
    }
}

fn number<J: Js>(js: J, value: &J::Value) -> f64 {
    js.numeric(value).unwrap_or(f64::NAN)
}
