use super::{Js, JsResult, model_metadata};
use crate::compaction_config::{Fact, error_details, validate_compaction_config};
use std::cmp::Ordering;

const FIELDS: [&str; 19] = [
    "auto",
    "maxInputTokens",
    "thresholdRatio",
    "retainRatio",
    "retainTokens",
    "summarizationProvider",
    "summarizationModel",
    "summarizationEffort",
    "maxSummaryTokens",
    "compactionRetries",
    "maxOverflowRetries",
    "maxSummaryInputChars",
    "maxSummaryRequestChars",
    "maxSummaryRequestBytes",
    "maxSummaryResponseBytes",
    "maxSummaryStreamEvents",
    "summaryTimeoutMs",
    "teardownTimeoutMs",
    "maxToolResultChars",
];

pub(super) fn capture<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get_static(args, "0")?;
    let intrinsics = js.get_static(args, "1")?;
    let state = Config {
        js,
        input,
        intrinsics,

        values: js.call_static(&js.global_value("Object")?, "create", &[js.null()])?,
    };
    let defaults = js.is_undefined(&state.input) && state.original_numbers()?;
    if let Some(error) = validate_compaction_config(|fact, fallback| state.read(fact, fallback, defaults))? {
        let (class, message) = error_details(error);
        return Err(js.error(class, message));
    }
    let mut fields = Vec::new();
    for key in FIELDS {
        if key != "summaryTimeoutMs" || js.has(&state.values, key)? {
            fields.push((key, js.get_static(&state.values, key)?));
        }
    }
    let result = js.record_static(&fields)?;
    let captured = js.get_static(args, "2")?;
    if !js.is_undefined(&captured) {
        let frozen = js.call_static(&js.global_value("Object")?, "freeze", &[result])?;
        js.call_static(&captured, "add", std::slice::from_ref(&frozen))?;
        return Ok(frozen);
    }
    Ok(result)
}

pub(super) fn is_captured<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    js.call_static(&js.get_static(args, "0")?, "has", &[js.get_static(args, "1")?])
}

struct Config<J: Js> {
    js: J,
    input: J::Value,
    intrinsics: J::Value,
    values: J::Value,
}

impl<J: Js> Config<J> {
    fn original_numbers(&self) -> JsResult<J, bool> {
        let js = self.js;
        let descriptor = js.get_static(&self.intrinsics, "descriptor")?;
        let own = |owner: J::Value, key: &str| {
            let field = js.invoke(&descriptor, &js.undefined(), &[owner, js.string(key)])?;
            js.opt_get_static(&field, "value")
        };
        let number = js.get_static(&self.intrinsics, "number")?;
        if !js.equal(&own(js.global_value("globalThis")?, "Number")?, &number) {
            return Ok(false);
        }
        for key in ["isFinite", "isSafeInteger"] {
            if !js.equal(&own(number.clone(), key)?, &js.get_static(&self.intrinsics, key)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn read(&self, fact: Fact, fallback: f64, defaults: bool) -> JsResult<J, f64> {
        let js = self.js;
        let present = match fact {
            Fact::HasRetainRatio => Some("retainRatio"),
            Fact::HasRetainTokens => Some("retainTokens"),
            Fact::HasProvider => Some("summarizationProvider"),
            Fact::HasModel => Some("summarizationModel"),
            Fact::HasSummaryTimeout => Some("summaryTimeoutMs"),
            _ => None,
        };
        if let Some(key) = present {
            return Ok(f64::from(
                !defaults && !js.is_undefined(&js.opt_get_static(&self.input, key)?),
            ));
        }
        if matches!(fact, Fact::CompareRatios) {
            let retain = js.get_static(&self.values, "retainRatio")?;
            let threshold = js.get_static(&self.values, "thresholdRatio")?;
            let order = model_metadata::compare(js, retain, threshold)?;
            return Ok(f64::from(matches!(order, Some(Ordering::Greater | Ordering::Equal))));
        }
        let key = FIELDS
            .get(fact as usize - Fact::Auto as usize)
            .ok_or_else(|| js.error("Error", "Unknown compaction configuration fact"))?;
        let raw = if defaults {
            js.undefined()
        } else {
            js.opt_get_static(&self.input, key)?
        };
        let value = if js.nullish(&raw) && !fallback.is_nan() {
            if matches!(fact, Fact::Auto) {
                js.boolean(fallback != 0.0)
            } else {
                js.number(fallback)
            }
        } else {
            raw
        };
        js.set(&self.values, key, &value)?;
        match fact {
            Fact::Auto => Ok(0.0),
            Fact::Provider | Fact::Model | Fact::Effort => self.text_fact(&value),
            Fact::MaxInputTokens | Fact::RetainTokens if js.is_undefined(&value) => Ok(f64::NEG_INFINITY),
            _ if defaults => Ok(fallback),
            Fact::ThresholdRatio | Fact::RetainRatio => self.number_fact(&value, fact, "isFinite"),
            _ => self.number_fact(&value, fact, "isSafeInteger"),
        }
    }

    fn text_fact(&self, value: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        if js.is_undefined(value) {
            return Ok(0.0);
        }
        let text = js.call_static(value, "trim", &[])?;
        Ok(f64::from(js.equal(&js.get_static(&text, "length")?, &js.number(0.0))))
    }

    fn number_fact(&self, value: &J::Value, fact: Fact, method: &'static str) -> JsResult<J, f64> {
        let js = self.js;
        let number = js.global_value("Number")?;
        let original = js.get_static(&self.intrinsics, "number")?;
        if js.equal(&number, &original) {
            let descriptor = js.get_static(&self.intrinsics, "descriptor")?;
            let descriptor = js.invoke(&descriptor, &js.undefined(), &[number.clone(), js.string(method)])?;
            let bound = js.opt_get_static(&descriptor, "value")?;
            if js.equal(&bound, &js.get_static(&self.intrinsics, method)?) {
                return Ok(js.numeric(value).filter(|n| n.is_finite()).unwrap_or(f64::NAN));
            }
        }
        if !js.truthy(&js.call_static(&number, method, std::slice::from_ref(value))?) {
            return Ok(f64::NAN);
        }
        self.overridden_fact(value, fact)
    }

    fn overridden_fact(&self, value: &J::Value, fact: Fact) -> JsResult<J, f64> {
        let js = self.js;
        let compare = |limit| model_metadata::compare(js, value.clone(), js.number(limit));
        let invalid = match fact {
            Fact::ThresholdRatio | Fact::RetainRatio => {
                matches!(compare(0.0)?, Some(Ordering::Less | Ordering::Equal))
                    || matches!(compare(1.0)?, Some(Ordering::Greater | Ordering::Equal))
            }
            Fact::SummaryTimeout | Fact::TeardownTimeout => {
                compare(1.0)? == Some(Ordering::Less) || compare(2_147_483_647.0)? == Some(Ordering::Greater)
            }
            Fact::RetainTokens | Fact::CompactionRetries | Fact::MaxOverflowRetries => {
                compare(0.0)? == Some(Ordering::Less)
            }
            _ => compare(1.0)? == Some(Ordering::Less),
        };
        Ok(if invalid { f64::NAN } else { f64::INFINITY })
    }
}
