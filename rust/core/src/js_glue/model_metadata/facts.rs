use super::values::{compare, nullish, positive_length};
use crate::{
    js_glue::{Js, JsResult, Type},
    model_limits::metadata::{MetadataFact as Fact, validate},
};
use std::cmp::Ordering;

pub(super) fn issue<J: Js>(js: J, [provider, model, info]: [J::Value; 3]) -> JsResult<J, Option<&'static str>> {
    let mut facts = Facts {
        js,
        provider,
        model,
        info,
        policy: None,
        capabilities: None,
        reasoning: None,
    };
    Ok(validate(|fact| facts.read(fact))?.reason())
}

struct Facts<J: Js> {
    js: J,
    provider: J::Value,
    model: J::Value,
    info: J::Value,
    policy: Option<[J::Value; 3]>,
    capabilities: Option<[J::Value; 3]>,
    reasoning: Option<J::Value>,
}

impl<J: Js> Facts<J> {
    fn read(&mut self, fact: Fact) -> JsResult<J, f64> {
        let js = self.js;
        let output = match fact {
            Fact::ProviderMatches => js.equal(&self.get("provider")?, &self.provider),
            Fact::IdMatches => js.equal(&self.get("id")?, &self.model),
            Fact::NameIsString => js.type_of(&self.get("name")?) == Type::String,
            Fact::NameIsEmpty => js.equal(&js.get_static(&self.get("name")?, "length")?, &js.number(0.0)),
            Fact::ContextWindowAboveMaximum
            | Fact::ContextDefaultAboveMaximum
            | Fact::DefaultOutputAboveMaximum
            | Fact::DefaultOutputClosesContext
            | Fact::MaxOutputClosesContext => self.limit(fact)?,
            Fact::HasReasoning => !js.is_undefined(&self.get("reasoning")?),
            Fact::ReasoningIsEmpty => self.reasoning_is_empty()?,
            Fact::ReasoningDuplicates => self.duplicates(&self.reasoning.clone().unwrap_or_else(|| js.undefined()))?,
            Fact::ReasoningHasInvalidEntry => self.invalid_entries(&self.efforts()?, true)?,
            Fact::InvalidInputModalities => self.invalid_capability(0)?,
            Fact::InvalidOutputModalities => self.invalid_capability(1)?,
            Fact::InvalidNativeTools => self.invalid_capability(2)?,
            _ => return self.read_capacity(fact),
        };
        Ok(f64::from(u8::from(output)))
    }

    fn read_capacity(&mut self, fact: Fact) -> JsResult<J, f64> {
        let js = self.js;
        let present = match fact {
            Fact::HasContext => !js.is_undefined(&self.get("context")?),
            Fact::HasDefaultOutput => !js.is_undefined(&self.get("defaultMaxTokens")?),
            Fact::HasMaxOutput => !js.is_undefined(&self.get("maxOutputTokens")?),
            Fact::HasContextMaximum => !js.is_undefined(&self.optional_context("maxContextWindow")?),
            Fact::ContextWindow => return Ok(self.numeric(&self.context("contextWindow")?)),
            Fact::DefaultOutput => return Ok(self.numeric(&self.get("defaultMaxTokens")?)),
            Fact::MaxOutput => return Ok(self.numeric(&self.get("maxOutputTokens")?)),
            Fact::CurrentContextWindow => return self.capacity(self.context("contextWindow")?),
            Fact::CurrentDefaultOutput => return self.capacity(self.get("defaultMaxTokens")?),
            Fact::CurrentMaxOutput => return self.capacity(self.get("maxOutputTokens")?),
            Fact::ContextMaximum => return self.context_policy(0),
            Fact::ContextDefault => return self.context_policy(1),
            Fact::StandardPriceInputTokens => return self.context_policy(2),
            _ => return Err(js.error("RangeError", "unknown model metadata capacity fact")),
        };
        Ok(f64::from(u8::from(present)))
    }

    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.info, key)
    }

    fn context(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.get("context")?, key)
    }

    fn optional_context(&self, key: &'static str) -> JsResult<J> {
        self.js.opt_get_static(&self.get("context")?, key)
    }

    fn numeric(&self, value: &J::Value) -> f64 {
        self.js.numeric(value).unwrap_or(f64::NAN)
    }

    fn capacity(&self, value: J::Value) -> JsResult<J, f64> {
        let js = self.js;
        if let Some(number) = js.numeric(&value) {
            return Ok(number);
        }
        let order = compare(js, value, js.number(0.0))?;
        Ok(f64::from(u8::from(!matches!(
            order,
            Some(Ordering::Less | Ordering::Equal)
        ))))
    }

    fn context_policy(&mut self, index: usize) -> JsResult<J, f64> {
        let js = self.js;
        if self.policy.is_none() {
            self.policy = Some([
                self.optional_context("maxContextWindow")?,
                self.optional_context("defaultContextWindow")?,
                self.optional_context("standardPriceInputTokens")?,
            ]);
        }
        let value = self.policy.as_ref().and_then(|values| values.get(index));
        let Some(value) = value.filter(|value| !js.is_undefined(value)) else {
            return Ok(f64::NEG_INFINITY);
        };
        let number = self.numeric(value);
        Ok(if number == f64::NEG_INFINITY { f64::NAN } else { number })
    }

    fn limit(&self, fact: Fact) -> JsResult<J, bool> {
        let js = self.js;
        let (left, right, inclusive) = match fact {
            Fact::ContextWindowAboveMaximum => {
                (self.context("contextWindow")?, self.context("maxContextWindow")?, false)
            }
            Fact::ContextDefaultAboveMaximum => (
                nullish(js, self.context("defaultContextWindow")?, || Ok(js.number(0.0)))?,
                self.context("maxContextWindow")?,
                false,
            ),
            Fact::DefaultOutputAboveMaximum => (self.get("defaultMaxTokens")?, self.get("maxOutputTokens")?, false),
            Fact::DefaultOutputClosesContext => (self.get("defaultMaxTokens")?, self.context("contextWindow")?, true),
            Fact::MaxOutputClosesContext => (
                self.get("maxOutputTokens")?,
                nullish(js, self.context("maxContextWindow")?, || self.context("contextWindow"))?,
                true,
            ),
            _ => return Err(js.error("RangeError", "unknown model metadata limit")),
        };
        let order = compare(js, left, right)?;
        Ok(order == Some(Ordering::Greater) || (inclusive && order == Some(Ordering::Equal)))
    }

    fn efforts(&self) -> JsResult<J> {
        self.js.get_static(&self.get("reasoning")?, "efforts")
    }

    fn reasoning_is_empty(&mut self) -> JsResult<J, bool> {
        let js = self.js;
        let id = js.function(move |[effort, _, _]| js.get_static(&effort, "id"))?;
        let ids = js.call(&self.efforts()?, "map", &[id])?;
        let empty = js.equal(&js.get_static(&ids, "length")?, &js.number(0.0));
        self.reasoning = Some(ids);
        Ok(empty)
    }

    fn duplicates(&self, values: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let set = js.new_instance("Set", std::slice::from_ref(values))?;
        Ok(!js.equal(&js.get_static(&set, "size")?, &js.get_static(values, "length")?))
    }

    fn invalid_capability(&mut self, index: usize) -> JsResult<J, bool> {
        if self.capabilities.is_none() {
            self.capabilities = Some([
                self.get("inputModalities")?,
                self.get("outputModalities")?,
                self.get("nativeTools")?,
            ]);
        }
        let Some(values) = self.capabilities.as_ref().and_then(|values| values.get(index)) else {
            return Ok(false);
        };
        crate::model_limits::metadata::invalid_capability(
            !self.js.is_undefined(values),
            || self.duplicates(values),
            || self.invalid_entries(values, false),
        )
    }

    fn invalid_entries(&self, values: &J::Value, reasoning: bool) -> JsResult<J, bool> {
        let js = self.js;
        let invalid = js.function(move |[value, _, _]| {
            if !reasoning {
                return Ok(js.boolean(js.type_of(&value) != Type::String || !positive_length(js, &value)?));
            }
            Ok(js.boolean(invalid_effort(js, &value)?))
        })?;
        Ok(js.truthy(&js.call(values, "some", &[invalid])?))
    }
}

fn invalid_effort<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    for key in ["id", "name"] {
        let field = js.get(value, key)?;
        if js.type_of(&field) != Type::String || !positive_length(js, &js.get(value, key)?)? {
            return Ok(true);
        }
    }
    Ok(false)
}
