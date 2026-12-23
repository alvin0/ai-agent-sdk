use super::freeze;
use crate::{
    accounting::rollup::merge_usage_counter_rows,
    attempts::{supplemented_attempt_coverage, terminal_attempt_coverage},
    js_glue::{Js, JsResult},
    runtime::policy,
};

const KEYS: [&str; 6] = [
    "inputTokens",
    "outputTokens",
    "totalTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "reasoningTokens",
];
const COVERAGE: [&str; 5] = ["missing", "partial", "complete", "not-applicable", "estimated"];

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let values = js.get_static(args, "1")?;
    execute(js, &operation, |index| js.get_static(&values, index))
}

pub(super) fn execute<J: Js>(js: J, operation: &str, get: impl Fn(&'static str) -> JsResult<J>) -> JsResult<J> {
    let counter = Counters { js };
    match operation {
        "mergeUsageLowerBounds" => counter.merge(get("0")?, get("1")?),
        "attemptCoverage" => counter.attempt_coverage(&get("0")?, &get("1")?),
        "supplementedCoverage" => counter.supplemented(get("0")?, js.truthy(&get("1")?), &get("2")?),
        "invalidAttemptUsage" => {
            let row = get("0")?;
            if counter.has_items(&js.get_static(&row, "invalidFields")?)?
                || js.truthy(&js.get_static(&row, "overflow")?)
            {
                counter.validation_error(&row, true)
            } else {
                Ok(js.undefined())
            }
        }
        "usageValidationError" => counter.validation_error(&get("0")?, counter.is(&get("1")?, "attempt")),
        "modelCallCoverage" => counter.call_coverage(get),
        "billedAttemptsWithoutUsage" => counter.billed(get("0")?, &get("1")?),
        "finishStatus" => counter.finish(&get("0")?),
        _ => Err(js.error("TypeError", "Unknown model call usage method")),
    }
}

struct Counters<J: Js> {
    js: J,
}

impl<J: Js> Counters<J> {
    fn is(&self, value: &J::Value, text: &str) -> bool {
        self.js.equal(value, &self.js.string(text))
    }

    fn has_items(&self, value: &J::Value) -> JsResult<J, bool> {
        Ok(self
            .js
            .numeric(&self.js.get_static(value, "length")?)
            .is_some_and(|length| length > 0.0))
    }

    fn keys_present(&self, row: J::Value) -> JsResult<J, bool> {
        let keys = self.js.call_static(&self.js.global_value("Object")?, "keys", &[row])?;
        self.has_items(&keys)
    }

    fn code(&self, code: u32) -> J::Value {
        let key = usize::try_from(code)
            .ok()
            .and_then(|code| COVERAGE.get(code))
            .copied()
            .unwrap_or("missing");
        self.js.string(key)
    }

    fn merge(&self, attempts: J::Value, call: J::Value) -> JsResult<J> {
        let js = self.js;
        let object = js.global_value("Object")?;
        let mut rows = [f64::NEG_INFINITY; 12];
        let read_order = KEYS.into_iter().flat_map(|key| [(&attempts, key), (&call, key)]);
        let (attempt_slots, call_slots) = rows.split_at_mut(6);
        let slots = attempt_slots
            .iter_mut()
            .zip(call_slots)
            .flat_map(|(left, right)| [left, right]);
        for ((input, key), slot) in read_order.zip(slots) {
            if js.truthy(&js.call_static(&object, "hasOwn", &[input.clone(), js.string(key)])?) {
                let value = js.get(input, key)?;
                *slot = self.as_counter(value)?;
            }
        }
        let merged = merge_usage_counter_rows(&rows)
            .ok_or_else(|| js.error("Error", "Cannot merge model call usage counters"))?;
        let (usage, flag) = merged
            .split_last()
            .map(|(flag, row)| (row, flag))
            .ok_or_else(|| js.error("Error", "Missing merged counters"))?;
        let supplemented = *flag == 1.0;
        let row = usage
            .try_into()
            .map_err(|_| js.error("Error", "Invalid merged counters"))?;
        let result = js.object()?;
        js.spread(&result, super::super::usage::validation(js, row)?)?;
        js.set_static(&result, "supplemented", &js.boolean(supplemented))?;
        Ok(result)
    }

    fn as_counter(&self, value: J::Value) -> JsResult<J, f64> {
        let js = self.js;
        if let Some(number) = js.numeric(&value) {
            return Ok(number);
        }
        let coercion = js.new_instance("Float64Array", &[js.array(&[value])?])?;
        Ok(js.numeric(&js.get_static(&coercion, "0")?).unwrap_or(f64::NAN))
    }

    fn attempt_coverage(&self, input: &J::Value, validated: &J::Value) -> JsResult<J> {
        let js = self.js;
        let not_sent = self.is(&js.get_static(input, "dispatchState")?, "not-sent");
        let complete = !not_sent
            && js.truthy(&js.get_static(validated, "complete")?)
            && !js.equal(&js.get_static(input, "usageFinal")?, &js.boolean(false));
        let counters = !not_sent && !complete && self.keys_present(js.get_static(validated, "reported")?)?;
        Ok(self.code(terminal_attempt_coverage(not_sent, complete, counters) as u32))
    }

    fn supplemented(&self, previous: J::Value, invalid: bool, reported: &J::Value) -> JsResult<J> {
        let counters = !invalid && self.is(&previous, "missing") && self.keys_present(reported.clone())?;
        let initial = if self.is(&previous, "missing") { 0.0 } else { -1.0 };
        if supplemented_attempt_coverage(initial, invalid, counters) == 1.0 {
            Ok(self.code(1))
        } else {
            Ok(previous)
        }
    }

    fn validation_error(&self, validated: &J::Value, attempt: bool) -> JsResult<J> {
        let js = self.js;
        let (message, code) = if js.truthy(&js.get_static(validated, "overflow")?) {
            let message = if attempt {
                "provider attempt usage counters overflowed safe integer validation"
            } else {
                "provider usage counters overflowed safe integer aggregation"
            };
            (js.string(message), "USAGE_COUNTER_OVERFLOW")
        } else {
            let prefix = if attempt {
                "provider attempt usage"
            } else {
                "provider usage"
            };
            let fields = js.call_static(&js.get_static(validated, "invalidFields")?, "join", &[js.string(", ")])?;
            let message = js.call_static(
                &js.string(prefix),
                "concat",
                &[js.string(" contained invalid fields: "), fields],
            )?;
            (message, "USAGE_INVALID")
        };
        freeze(
            js,
            js.record_static(&[
                ("type", js.string("UsageValidationError")),
                ("message", message),
                ("code", js.string(code)),
            ])?,
        )
    }

    fn call_coverage(&self, get: impl Fn(&'static str) -> JsResult<J>) -> JsResult<J> {
        let js = self.js;
        let attempts = get("0")?;
        let coverage = policy::decide(5, |fact| {
            Ok::<_, J::Error>(match fact {
                0 => u32::from(self.has_items(&attempts)?),
                1 => u32::from(js.truthy(&get("1")?)),
                2 => self.validation_rank(&get("2")?)?,
                _ => u32::from(js.truthy(&get("3")?)),
            })
        })?;
        if coverage == 4 {
            super::super::usage::execute(js, "usageCoverage", attempts, || Ok(js.undefined()))
        } else {
            Ok(self.code(coverage))
        }
    }

    fn validation_rank(&self, validation: &J::Value) -> JsResult<J, u32> {
        let js = self.js;
        if js.is_undefined(validation) {
            return Ok(0);
        }
        Ok(1 + u32::from(js.truthy(&js.get_static(validation, "complete")?)))
    }

    fn billed(&self, attempts: J::Value, coverage: &J::Value) -> JsResult<J> {
        let js = self.js;
        if self.has_items(&attempts)? {
            return super::super::usage::execute(js, "billedWithoutUsage", attempts, || Ok(js.undefined()));
        }
        Ok(self.js.number(f64::from(u8::from(
            self.is(coverage, "missing") || self.is(coverage, "partial"),
        ))))
    }

    fn finish(&self, chunk: &J::Value) -> JsResult<J> {
        let js = self.js;
        let number = policy::decide(7, |fact| {
            let kind = js.get_static(&js.get_static(chunk, "reason")?, "kind")?;
            Ok::<_, J::Error>(u32::from(self.is(&kind, if fact == 0 { "aborted" } else { "error" })))
        })?;
        Ok(js.string(match number {
            2 => "aborted",
            1 => "error",
            _ => "success",
        }))
    }
}

// The validation tuple is internal to a close. Project just the counters for
// ordinary reports. Only error reporting needs field lists and overflow flags.
pub(super) fn close<J: Js>(js: J, input: &J::Value) -> JsResult<J, [J::Value; 3]> {
    use crate::js_glue::usage;
    let source = js.get_static(input, "reported")?;
    let validated = crate::accounting::validate_usage_counters(&usage::row(js, &source)?, true);
    let [_, _, _, _, _, _, bad, relationships, flags] = validated;
    let counters = Counters { js };
    let not_sent = counters.is(&js.get_static(input, "dispatchState")?, "not-sent");
    let complete =
        !not_sent && usage::has_flag(flags, 1.0) && !js.equal(&js.get_static(input, "usageFinal")?, &js.boolean(false));
    let present = validated[..6].iter().any(|&n| n != usage::MISSING);
    let coverage =
        counters.code(terminal_attempt_coverage(not_sent, complete, !not_sent && !complete && present) as u32);
    if bad == 0. && relationships == 0. && !usage::has_flag(flags, 2.) {
        return Ok([
            coverage,
            usage::counters(js, &validated, usage::has_flag(flags, 4.))?,
            js.undefined(),
        ]);
    }
    let detail = usage::validation(js, &validated)?;
    let error = execute(js, "invalidAttemptUsage", |_| Ok(detail.clone()))?;
    Ok([coverage, js.get_static(&detail, "reported")?, error])
}
