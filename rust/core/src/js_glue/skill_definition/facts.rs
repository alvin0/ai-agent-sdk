use super::{Definition, unexpected};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::{Value, json};

impl<J: Js> Definition<J> {
    pub(super) fn check(&self, operation: &str, value: &J::Value, context: &Value) -> JsResult<J, ()> {
        self.policy(operation, context, |effect, payload| {
            self.fact((operation, value), effect, &payload)
        })?;
        Ok(())
    }

    pub(super) fn check_resource(&self, entry: &J::Value, id: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let path = js.get_static(entry, "0")?;
        let content = js.get_static(entry, "1")?;
        let context = self.encode(js.record(&[("path", path), ("id", id)])?)?;
        self.policy("definitionResource", &context, |_, _| {
            if js.type_of(&content) == Type::String {
                self.encode(js.get_static(&content, "length")?)
            } else {
                Ok(Value::Null)
            }
        })?;
        Ok(())
    }

    pub(super) fn check_summary(&self, resource: &J::Value, id: J::Value) -> JsResult<J, ()> {
        self.check("definitionResourceSummary", resource, &self.encode(id)?)
    }

    fn fact(&self, (operation, value): (&str, &J::Value), effect: &str, payload: &Value) -> JsResult<J, Value> {
        let js = self.js;
        let key = payload.as_str().unwrap_or_default();
        let observed = match effect {
            "identity" if operation == "definition" => self.identity(js.get_static(value, "id")?),
            "identity" => js.global_call("String", &[js.get_static(value, "id")?])?,
            "text" if key == "resourceBase.value" => {
                let base = js.get_static(value, "resourceBase")?;
                if js.is_undefined(&base) {
                    self.text_fact(js.undefined())?
                } else {
                    let facts = self.text_fact(js.get_static(&js.get_static(value, "resourceBase")?, "value")?)?;
                    js.set(&facts, "present", &js.boolean(true))?;
                    facts
                }
            }
            "text" => self.text_fact(js.get(value, key)?)?,
            "optionalInvocation" => return self.invocation(value),
            "kind" => {
                let kind = js.get_static(value, "kind")?;
                if js.type_of(&kind) == Type::String {
                    js.get_static(value, "kind")?
                } else {
                    js.null()
                }
            }
            "method" => return Ok(json!(type_name(js, &js.get(value, key)?))),
            "object" => js.boolean(js.type_of(value) == Type::Object && !js.is_array(value)?),
            "present" => js.boolean(!js.is_undefined(&js.get(value, key)?)),
            "candidateProvider" => js.get_static(value, "provider")?,
            "candidateIdentity" | "candidateText" | "candidateInvocation" => {
                self.candidate_fact(effect, value, payload)?
            }
            "reject" => {
                let payload = self.decode(payload.clone())?;
                return Err(self.reject(js.get_static(&payload, "0")?, js.get_static(&payload, "1")?)?);
            }
            "summaryPath" => {
                let path = js.get_static(value, "path")?;
                let length = js.get_static(&path, "length")?;
                js.record(&[("path", path), ("length", length)])?
            }
            "summarySize" => {
                let size = js.get(value, key)?;
                if js.is_undefined(&size) {
                    return Ok(json!({"present": false}));
                }
                js.record(&[
                    ("present", js.boolean(true)),
                    ("value", size),
                    ("path", js.get_static(value, "path")?),
                ])?
            }
            _ => return Err(unexpected(js, effect)),
        };
        self.encode(observed)
    }

    fn candidate_fact(&self, effect: &str, value: &J::Value, payload: &Value) -> JsResult<J> {
        let js = self.js;
        match effect {
            "candidateIdentity" => self.candidate_read(payload, || Ok(self.identity(js.get_static(value, "id")?))),
            "candidateText" => {
                let key = payload.get(0).and_then(Value::as_str).unwrap_or_default();
                let reason = payload.get(1).unwrap_or(&Value::Null);
                self.candidate_read(reason, || {
                    let fact = self.text_fact(js.get(value, key)?)?;
                    let id = js.global_call("String", &[js.get_static(value, "id")?])?;
                    js.array(&[fact, id])
                })
            }
            "candidateInvocation" => self.candidate_read(payload, || {
                let [(model, _), (user, _)] = crate::skill::DEFAULT_INVOCATION;
                let flag = js.opt_get_static(&js.get_static(value, "invocation")?, model)?;
                let valid = js.type_of(&flag) == Type::Boolean
                    && js.type_of(&js.get_static(&js.get_static(value, "invocation")?, user)?) == Type::Boolean;
                Ok(js.boolean(valid))
            }),
            _ => Err(unexpected(js, effect)),
        }
    }

    fn invocation(&self, value: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        if js.is_undefined(&js.get_static(value, "invocation")?) {
            return Ok(json!([]));
        }
        let pairs = self.entries(js.get_static(value, "invocation")?)?;
        let mut facts = Vec::new();
        for pair in pairs {
            let value = js.get_static(&pair, "1")?;
            if !js.is_undefined(&value) {
                let label = js.call_static(&js.string("invocation."), "concat", &[js.get_static(&pair, "0")?])?;
                facts.push(js.array(&[label, js.boolean(js.type_of(&value) == Type::Boolean)])?);
            }
        }
        self.encode(js.array(&facts)?)
    }

    fn text_fact(&self, value: J::Value) -> JsResult<J> {
        let js = self.js;
        let string = js.type_of(&value) == Type::String;
        let non_empty = string && !js.equal(&js.call_static(&value, "trim", &[])?, &js.string(""));
        js.record(&[
            ("present", js.boolean(!js.is_undefined(&value))),
            ("nonEmpty", js.boolean(non_empty)),
            (
                "length",
                if string {
                    js.get_static(&value, "length")?
                } else {
                    js.undefined()
                },
            ),
        ])
    }

    fn candidate_read(&self, reason: &Value, read: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
        let js = self.js;
        match read() {
            Ok(value) => Ok(value),
            Err(error) => {
                let value = js.caught(error)?;
                if js.is_instance(&value, &self.candidate_error)? {
                    return Err(js.throw(value));
                }
                let message = if js.is_instance(&value, &js.global_value("Error")?)? {
                    js.get_static(&value, "message")?
                } else {
                    js.string("invalid skill candidate")
                };
                Err(self.reject(self.decode(reason.clone())?, message)?)
            }
        }
    }

    fn reject(&self, reason: J::Value, message: J::Value) -> JsResult<J, J::Error> {
        let js = self.js;
        Ok(js.throw(js.construct(&self.candidate_error, &[reason, message])?))
    }
}

fn type_name<J: Js>(js: J, value: &J::Value) -> &'static str {
    match js.type_of(value) {
        Type::Undefined => "undefined",
        Type::String => "string",
        Type::Function => "function",
        Type::Boolean => "boolean",
        Type::Number => "number",
        _ => "object",
    }
}
