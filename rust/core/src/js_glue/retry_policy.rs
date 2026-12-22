use super::{Js, JsResult, leaf_effect as effect};
use crate::{
    io::bridge::policy::{Fault, policy_fault},
    leaf::retry::{number_fact, read_number},
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let config = js.get(args, "1")?;
    let argument = js.get(args, "2")?;
    match action.as_str() {
        "resolve" => resolve(js, &config, argument, &js.get(args, "3")?),
        "backoff" => backoff(js, &config, &argument, &js.get(args, "3")?),
        "delay" => {
            let requested = js.get_static(&argument, "providerRetryAfterMs")?;
            let result = effect::leaf(js, "retryRequestedDelay", &fact(js, &requested), |kind, _| {
                let value = js.get(&config, if kind == "mode" { "mode" } else { "maxDelayMs" })?;
                Ok(if kind == "mode" {
                    json!(js.text(&value))
                } else {
                    fact(js, &value)
                })
            })?;
            if result.is_null() {
                backoff(js, &config, &js.get(args, "3")?, &js.get(args, "4")?)
            } else if result == "give-up" {
                Ok(js.string("give-up"))
            } else {
                Ok(js.number(read_number(&result)))
            }
        }
        "allowed" => {
            let result = effect::leaf(js, "retryAllowed", &Value::Null, |kind, _| {
                Ok(match kind {
                    "mode" => json!(js.text(&js.get_static(&config, "mode")?)),
                    "matchesCode" => json!(js.truthy(&js.call_static(
                        &js.get_static(&config, "retryableCodes")?,
                        "includes",
                        std::slice::from_ref(&argument),
                    )?)),
                    "attempt" => fact(js, &js.get(args, "3")?),
                    _ => fact(js, &js.get_static(&config, "maxRetries")?),
                })
            })?;
            effect::decode(js, &result)
        }
        _ => Err(js.error("TypeError", "Unknown Core retry operation")),
    }
}

fn fact<J: Js>(js: J, value: &J::Value) -> Value {
    js.numeric(value).map_or(Value::Null, number_fact)
}

fn backoff<J: Js>(js: J, policy: &J::Value, attempt: &J::Value, random: &J::Value) -> JsResult<J> {
    let result = effect::leaf(js, "retryBackoff", &fact(js, attempt), |kind, exponent| {
        let property = match kind {
            "initialDelay" => "initialDelayMs",
            "maxDelay" => "maxDelayMs",
            "jitter" => "jitterRatio",
            "exponent" => {
                let power = js.call_static(
                    &js.global_value("Math")?,
                    "pow",
                    &[js.number(2.0), js.number(read_number(&exponent))],
                )?;
                return Ok(fact(js, &power));
            }
            _ => return Ok(fact(js, &js.invoke(random, &js.undefined(), &[])?)),
        };
        Ok(fact(js, &js.get(policy, property)?))
    })?;
    Ok(js.number(read_number(&result)))
}

struct Config<'a, J: Js> {
    js: J,
    input: &'a J::Value,
    codes: J::Value,
    copied: J::Value,
    backoff: J::Value,
    negative_retries: bool,
    negative_jitter: bool,
}

fn resolve<J: Js>(js: J, input: &J::Value, path: J::Value, cache: &J::Value) -> JsResult<J> {
    let present = !js.is_undefined(input);
    let facts = json!({"path": effect::encode(js, path)?, "present": present});
    let mut config = Config {
        js,
        input,
        codes: js.undefined(),
        copied: js.undefined(),
        backoff: js.undefined(),
        negative_retries: false,
        negative_jitter: false,
    };
    let result = effect::run(
        js,
        &facts,
        |value, host| {
            crate::runtime::dispatch_policy("retryConfig", value, &mut |kind, payload| {
                host(kind, payload).map_err(|fault| {
                    fault.handle.map_or_else(
                        || policy_fault(fault.name, fault.message),
                        |handle| json!({"handle": handle}),
                    )
                })
            })
            .map_err(|fault| Fault {
                handle: fault
                    .get("handle")
                    .and_then(Value::as_u64)
                    .and_then(|id| u32::try_from(id).ok()),
                ..Fault::new(
                    "Error",
                    fault.get("message").and_then(Value::as_str).unwrap_or_default(),
                )
            })
        },
        |kind, fallback| config.read(kind, fallback),
    )?;
    config.publish(&result, cache, present)
}

impl<J: Js> Config<'_, J> {
    fn read(&mut self, kind: &str, fallback: Value) -> JsResult<J, Value> {
        let js = self.js;
        Ok(match kind {
            "mode" => json!(js.text(&js.get_static(self.input, "mode")?)),
            "keys" => self.keys(self.input)?,
            "backoffKeys" => self.keys(&self.backoff)?,
            "captureCodes" => {
                self.codes = js.get_static(self.input, "retryableCodes")?;
                json!(!js.nullish(&self.codes))
            }
            "codesEmpty" => json!(js.numeric(&js.get_static(&self.codes, "length")?) == Some(0.0)),
            "codesInvalid" => {
                // Keep the caller's Array#some receiver and its sparse-array semantics.
                let predicate = js.function(move |[value, _, _]| {
                    Ok(js.boolean(js.string_units(&value).is_none_or(|length| length == 0.0)))
                })?;
                json!(js.truthy(&js.call_static(&self.codes, "some", &[predicate])?))
            }
            "codesDuplicate" => {
                let unique = js.new_instance("Set", std::slice::from_ref(&self.codes))?;
                json!(!js.equal(&js.get_static(&unique, "size")?, &js.get_static(&self.codes, "length")?))
            }
            "copyCodes" => {
                let codes = js.call_static(&js.global_value("Array")?, "from", std::slice::from_ref(&self.codes))?;
                self.copied = effect::freeze(js, codes)?;
                Value::Null
            }
            "captureBackoff" => {
                self.backoff = js.get_static(self.input, "backoff")?;
                json!(!js.is_undefined(&self.backoff))
            }
            name => self.numeric_field(name, fallback)?,
        })
    }

    fn keys(&self, value: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        effect::encode(
            js,
            js.call_static(&js.global_value("Object")?, "keys", std::slice::from_ref(value))?,
        )
    }

    fn numeric_field(&mut self, name: &str, fallback: Value) -> JsResult<J, Value> {
        let js = self.js;
        let value = if name == "maxRetries" {
            js.get_static(self.input, "maxRetries")?
        } else {
            js.opt_get(&self.backoff, name)?
        };
        let number = js.numeric(&value);
        let negative_zero = number.is_some_and(|value| value == 0.0 && value.is_sign_negative());
        match name {
            "maxRetries" => self.negative_retries = negative_zero,
            "jitterRatio" => self.negative_jitter = negative_zero,
            _ => {}
        }
        Ok(if js.nullish(&value) { fallback } else { json!(number) })
    }

    fn publish(&self, result: &Value, cache: &J::Value, present: bool) -> JsResult<J> {
        let js = self.js;
        let mode = result.get("mode").and_then(Value::as_str).unwrap_or_default();
        let policy = js.record(&[("mode", js.string(mode))])?;
        if mode == "normal" {
            let retries = if self.negative_retries {
                js.number(-0.0)
            } else {
                self.field(result, "maxRetries")?
            };
            js.define(&policy, "maxRetries", &retries)?;
            let codes = if !js.is_undefined(&self.copied) {
                self.copied.clone()
            } else if present {
                effect::freeze(js, self.field(result, "retryableCodes")?)?
            } else {
                default_codes(js, cache, || self.field(result, "retryableCodes"))?
            };
            js.define(&policy, "retryableCodes", &codes)?;
        }
        for name in ["initialDelayMs", "maxDelayMs", "jitterRatio"] {
            let value = if name == "jitterRatio" && self.negative_jitter {
                js.number(-0.0)
            } else {
                self.field(result, name)?
            };
            js.define(&policy, name, &value)?;
        }
        effect::freeze(js, policy)
    }

    fn field(&self, result: &Value, key: &str) -> JsResult<J> {
        effect::decode(self.js, result.get(key).unwrap_or(&Value::Null))
    }
}

fn default_codes<J: Js>(js: J, cache: &J::Value, create: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    let existing = js.get_static(cache, "codes")?;
    if !js.is_undefined(&existing) {
        return Ok(existing);
    }
    let codes = effect::freeze(js, create()?)?;
    js.set(cache, "codes", &codes)?;
    Ok(codes)
}
