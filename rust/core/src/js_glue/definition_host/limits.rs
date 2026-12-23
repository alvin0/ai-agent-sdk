use super::{Definition, Js, JsResult, Type, Value, definition};
use definition::{Field, Read};

impl<J: Js> Definition<J> {
    pub(super) fn read_text(&self, input: &J::Value, key: &J::Value) -> JsResult<J> {
        let js = self.js;
        let value = self.at(input, key)?;
        if !js.equal(key, &js.string("id")) {
            return self.text(value);
        }
        if js.type_of(&value) == Type::String
            && self.original("RegExp", "test", "regexTest")?
            && self.original("RegExp", "exec", "regexExec")?
        {
            return Ok(value);
        }
        js.call(&js.get(&self.api, "identifier")?, "test", &[value])
    }

    pub(super) fn text(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        if js.type_of(&value) == Type::String && self.original("String", "trim", "trim")? {
            return Ok(value);
        }
        let trimmed = js.call(&value, "trim", &[])?;
        Ok(js.boolean(!js.equal(&js.get(&trimmed, "length")?, &js.number(0.0))))
    }

    fn original(&self, constructor: &'static str, key: &str, expected: &str) -> JsResult<J, bool> {
        let js = self.js;
        let proto = js.get(&js.global_value(constructor)?, "prototype")?;
        let descriptor = js.call(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[proto, js.string(key)],
        )?;
        Ok(js.equal(&js.opt_get(&descriptor, "value")?, &js.get(&self.api, expected)?))
    }

    pub(super) fn limits(&self, input: &J::Value) -> JsResult<J, Value> {
        let result = definition::first_invalid(|field, operation| self.limit_fact(input, field, operation))?;
        Ok(Value::from(result))
    }

    fn limit_fact(&self, input: &J::Value, field: Field, operation: Read) -> JsResult<J, f64> {
        let js = self.js;
        let key = match field {
            Field::MaxTurns => "maxTurns",
            Field::MaxTokens => "maxTokens",
            Field::ContextWindow => "contextWindow",
            Field::InputModalities => "inputModalities",
            Field::MaxToolCalls => "maxToolCalls",
        };
        if operation == Read::Integer {
            return self.integer(input, key);
        }
        let value = js.get(input, key)?;
        let numeric = |value| f64::from(u8::from(value));
        match operation {
            Read::Present => Ok(numeric(!js.is_undefined(&value))),
            Read::Auto => Ok(numeric(js.equal(&value, &js.string("auto")))),
            Read::Minimum => {
                if js.type_of(&value) == Type::Number {
                    return Ok(js.numeric(&value).unwrap_or(f64::NAN));
                }
                let value = js.global_call("Number", &[value])?;
                Ok(numeric(!js.numeric(&value).is_some_and(|n| n < 1.0)))
            }
            Read::Empty => Ok(numeric(js.equal(&js.get(&value, "length")?, &js.number(0.0)))),
            Read::Duplicates => {
                let set = js.new_instance("Set", &[value])?;
                Ok(numeric(!js.equal(
                    &js.get(&set, "size")?,
                    &js.get(&js.get(input, "inputModalities")?, "length")?,
                )))
            }
            Read::Integer => unreachable!(),
        }
    }

    fn integer(&self, input: &J::Value, key: &str) -> JsResult<J, f64> {
        let js = self.js;
        let number = js.global_value("Number")?;
        let method = if key == "maxToolCalls" {
            "isInteger"
        } else {
            "isSafeInteger"
        };
        let predicate = js.get(&number, method)?;
        let value = js.get(input, key)?;
        if js.equal(&predicate, &js.get(&self.api, method)?) {
            return Ok(if js.type_of(&value) == Type::Number {
                js.numeric(&value).unwrap_or(f64::NAN)
            } else {
                f64::NAN
            });
        }
        Ok(if js.truthy(&js.invoke(&predicate, &number, &[value])?) {
            1.0
        } else {
            f64::NAN
        })
    }
}
