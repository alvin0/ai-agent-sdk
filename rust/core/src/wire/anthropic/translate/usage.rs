use crate::wire::codec::put;
use serde_json::{Map, Value, json};

#[derive(Default)]
pub(super) struct Usage {
    input: Option<Value>,
    output: Option<Value>,
    cache_read: Option<Value>,
    cache_write: Option<Value>,
    seen: bool,
}

impl Usage {
    pub(super) fn progress(&mut self, usage: Option<&Value>) -> Vec<Value> {
        if let Some(usage) = usage.filter(|usage| usage.is_object() || usage.is_array()) {
            update(&mut self.input, usage.get("input_tokens"));
            update(&mut self.output, usage.get("output_tokens"));
            update(
                &mut self.cache_read,
                usage.get("cache_read_input_tokens").filter(|value| !value.is_null()),
            );
            update(
                &mut self.cache_write,
                usage
                    .get("cache_creation_input_tokens")
                    .filter(|value| !value.is_null()),
            );
            self.seen = true;
        }
        self.report()
            .map(|usage| json!({ "type": "usage-progress", "usage": usage }))
            .into_iter()
            .collect()
    }

    pub(super) fn report(&self) -> Option<Value> {
        if !self.seen {
            return None;
        }
        let mut report = Map::new();
        put(&mut report, "inputTokens", self.input.as_ref());
        put(&mut report, "outputTokens", self.output.as_ref());
        put(
            &mut report,
            "cacheReadTokens",
            self.cache_read.as_ref().filter(|value| value.as_f64() != Some(0.0)),
        );
        put(
            &mut report,
            "cacheWriteTokens",
            self.cache_write.as_ref().filter(|value| value.as_f64() != Some(0.0)),
        );
        let zero = json!(0);
        let counters = [
            self.input.as_ref(),
            self.cache_read.as_ref().or(Some(&zero)),
            self.cache_write.as_ref().or(Some(&zero)),
            self.output.as_ref(),
        ];
        if let Some(total) = counters
            .into_iter()
            .try_fold(0.0, |total, value| Some(total + counter(value?)?))
        {
            report.insert("totalTokens".into(), json!(total));
        }
        Some(Value::Object(report))
    }
}

fn update(counter: &mut Option<Value>, value: Option<&Value>) {
    if let Some(value) = value {
        *counter = Some(value.clone());
    }
}

fn counter(value: &Value) -> Option<f64> {
    let value = value.as_f64()?;
    (value.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(&value)).then_some(value)
}
