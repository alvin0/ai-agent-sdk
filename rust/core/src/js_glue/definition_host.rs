mod capture;
mod limits;
pub(super) mod scalar;

use super::{Js, JsResult, Type, sync_policy};
use crate::{agent_definition::inherit, agent_mode::definition};
use serde_json::Value;
use std::cell::RefCell;

struct Definition<J: Js> {
    js: J,
    api: J::Value,
    input: J::Value,
    overrides: J::Value,
    rows: RefCell<Rows<J::Value>>,
}

struct Rows<V> {
    values: Vec<V>,
    identity: Vec<V>,
    iterator: Option<V>,
    row: Option<V>,
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let method = js.text(&js.get(args, "0")?).unwrap_or_default();
    let api = js.get_static(args, "1")?;
    let mut input = js.get_static(args, "2")?;
    if method == "define" && js.has(&api, "definitionInput")? {
        let capture = js.call_static(&api, "definitionInput", &[input])?;
        input = js.get_static(&capture, "0")?;
        if let Some(text) = js.text(&js.get_static(&capture, "1")?)
            && let Some(result) = scalar::define(js, &api, &input, &text)?
        {
            return Ok(result);
        }
    }
    general(js, &method, Definition::new(js, api, input, js.get_static(args, "3")?))
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn general<J: Js>(js: J, method: &str, host: Definition<J>) -> JsResult<J> {
    match method {
        "define" => host.define(),
        "merge" => host.merge(),
        "output" => host.output(host.input.clone()),
        _ => Err(js.error("TypeError", "Unknown agent definition operation")),
    }
}

impl<J: Js> Definition<J> {
    fn new(js: J, api: J::Value, input: J::Value, overrides: J::Value) -> Self {
        Self {
            js,
            api,
            input,
            overrides,
            rows: RefCell::new(Rows {
                values: Vec::new(),
                identity: Vec::new(),
                iterator: None,
                row: None,
            }),
        }
    }

    fn define(&self) -> JsResult<J> {
        let result = self.policy("define", Self::effect);
        if result.is_err() {
            let iterator = self.rows.borrow_mut().iterator.take();
            if let Some(iterator) = iterator {
                super::agent::close_iterator(self.js, &iterator);
            }
        }
        Ok(self.value(&result?))
    }

    fn effect(&self, name: &str, argument: Value) -> JsResult<J, Value> {
        let js = self.js;
        let input = &self.input;
        let row = self.rows.borrow().row.clone().unwrap_or_else(|| js.undefined());
        let argument_value = || self.host_value(&argument);
        let value = match name {
            "read" => self.read_text(input, &argument_value()?)?,
            "identity" => return self.read_identity(input),
            "identityRead" => {
                let value = index(&argument)
                    .and_then(|index| self.rows.borrow().identity.get(index).cloned())
                    .unwrap_or_else(|| js.undefined());
                self.text(value)?
            }
            "limits" => return self.limits(input),
            "iterator" => {
                let mut items = self.at(input, &argument_value()?)?;
                if js.nullish(&items) {
                    items = js.array(&[])?;
                }
                let iterator = super::agent::sync_iterator(js, &items)?;
                self.rows.borrow_mut().iterator = Some(iterator);
                return Ok(Value::Null);
            }
            "next" => return self.next(),
            _ => return self.member_effect(name, argument, row),
        };
        self.portable(value)
    }

    fn member_effect(&self, name: &str, argument: Value, row: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let argument_value = || self.host_value(&argument);
        let value = match name {
            "toolName" | "toolDescription" => self.tool_text(&row, name)?,
            "hasParameters" => {
                let parameters = js.get(&row, "parameters")?;
                return Ok(Value::Bool(
                    matches!(js.type_of(&parameters), Type::Object | Type::Null)
                        && !js.equal(&js.get(&row, "parameters")?, &js.null()),
                ));
            }
            "canExecute" => return Ok(Value::Bool(js.type_of(&js.get(&row, "execute")?) == Type::Function)),
            "validToolTimeout" => self.valid_timeout(&row)?,
            "member" => self.at(&row, &argument_value()?)?,
            "hasSkills" => self.has_skills(&self.input)?,
            _ => return self.capture_effect(name, argument, row),
        };
        self.portable(value)
    }

    fn capture_effect(&self, name: &str, argument: Value, row: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let input = &self.input;
        let argument_value = || self.host_value(&argument);
        let value = match name {
            "validateSkillId" => {
                self.api("validateSkillId", &[row.clone(), js.string("agent skill")])?;
                row
            }
            "validateSkillSource" => {
                self.api("validateSkillSource", std::slice::from_ref(&row))?;
                return Ok(serde_json::json!({
                    "inline": js.equal(&js.get(&row, "kind")?, &js.string("skill")),
                    "id": self.portable(js.get(&row, "id")?)?,
                }));
            }
            "ref" => return Ok(self.reference(self.at(input, &argument_value()?)?)),
            "captureValue" => return self.capture_value(input, &argument),
            "literal" => return Ok(self.hold(argument_value()?)),
            "object" => return Ok(self.hold(self.object(&argument, false)?)),
            _ => return Err(js.error("Error", "Unknown definition effect")),
        };
        self.portable(value)
    }

    fn host_value(&self, value: &Value) -> JsResult<J> {
        match value {
            Value::String(value) if !value.contains(crate::js_json_utf16::MARKER) => Ok(self.js.string(value)),
            _ => sync_policy::decode(self.js, value.clone()),
        }
    }

    fn portable(&self, value: J::Value) -> JsResult<J, Value> {
        let js = self.js;
        match js.type_of(&value) {
            Type::Undefined | Type::Null | Type::Function => Ok(Value::Null),
            Type::Boolean => Ok(Value::Bool(js.truthy(&value))),
            Type::Number => Ok(js
                .numeric(&value)
                .and_then(serde_json::Number::from_f64)
                .map_or(Value::Null, Value::Number)),
            Type::String
                if let Some(text) = js.text(&value)
                    && !text.contains(['\u{fffd}', crate::js_json_utf16::MARKER]) =>
            {
                Ok(Value::String(text))
            }
            _ => {
                let wrapped = js.record_static(&[("value", value)])?;
                let mut encoded = sync_policy::encode(js, wrapped)?;
                Ok(encoded.get_mut("value").map_or(Value::Null, Value::take))
            }
        }
    }

    fn policy(&self, name: &str, effect: fn(&Self, &str, Value) -> JsResult<J, Value>) -> JsResult<J, Value> {
        let js = self.js;
        sync_policy::run(
            js,
            (crate::agent_definition::policy, name, &Value::Null),
            |kind, payload| effect(self, kind, payload),
        )
    }

    fn merge(&self) -> JsResult<J> {
        let slot = self.policy("definitionMerge", Self::merge_effect)?;
        Ok(self.value(&slot))
    }

    fn merge_effect(&self, name: &str, argument: Value) -> JsResult<J, Value> {
        let js = self.js;
        let source = &self.input;
        let overrides = &self.overrides;
        match name {
            "inherited" => {
                let key = self.host_value(&argument)?;
                let override_value = self.at(overrides, &key)?;
                let replacement = (!js.nullish(&override_value)).then_some(Ok(override_value));
                Ok(self.reference(inherit::field(replacement, || self.at(source, &key))?))
            }
            "mergeCompaction" => self.merge_compaction(source, overrides),
            _ => Ok(self.hold(self.object(&argument, false)?)),
        }
    }

    fn merge_compaction(&self, source: &J::Value, overrides: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let value = js.get(overrides, "compaction")?;
        let policy = inherit::compaction(
            (!js.nullish(&value)).then_some(value),
            || Ok(js.equal(&js.get(source, "compaction")?, &js.boolean(false))),
            |key| {
                let value = self.at(&js.get(source, "compaction")?, &js.string(key))?;
                Ok((!js.is_undefined(&value)).then_some(value))
            },
        )?;
        let selected = match policy {
            inherit::Summary::Replace(value) => value,
            inherit::Summary::Disabled => js.boolean(false),
            inherit::Summary::Inherit(fields) => {
                let entries = fields
                    .into_iter()
                    .map(|(key, value)| js.array(&[js.string(key), value]))
                    .collect::<Result<Vec<_>, _>>()?;
                js.call(&js.global_value("Object")?, "fromEntries", &[js.array(&entries)?])?
            }
        };
        Ok(self.reference(selected))
    }

    fn api(&self, name: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.api, name, args)
    }

    fn at(&self, object: &J::Value, key: &J::Value) -> JsResult<J> {
        self.js
            .call(&self.js.global_value("Reflect")?, "get", &[object.clone(), key.clone()])
    }

    fn value(&self, slot: &Value) -> J::Value {
        index(slot)
            .and_then(|index| self.rows.borrow().values.get(index).cloned())
            .unwrap_or_else(|| self.js.undefined())
    }

    fn hold(&self, value: J::Value) -> Value {
        let mut rows = self.rows.borrow_mut();
        let index = rows.values.len();
        rows.values.push(value);
        Value::from(index)
    }

    fn reference(&self, value: J::Value) -> Value {
        let js = self.js;
        let nullish = js.nullish(&value);
        let missing = js.is_undefined(&value);
        serde_json::json!({ "id": self.hold(value), "nullish": nullish, "missing": missing })
    }

    fn object(&self, rows: &Value, freeze: bool) -> JsResult<J> {
        let js = self.js;
        let mut entries = Vec::new();
        for row in rows.as_array().into_iter().flatten() {
            let key = self.host_value(sync_policy::slot(row, 0))?;
            entries.push(js.array(&[key, self.value(sync_policy::slot(row, 1))])?);
        }
        let object = js.global_value("Object")?;
        let result = js.call(&object, "fromEntries", &[js.array(&entries)?])?;
        if freeze {
            js.call(&object, "freeze", &[result])
        } else {
            Ok(result)
        }
    }

    fn read_identity(&self, input: &J::Value) -> JsResult<J, Value> {
        let js = self.js;
        let mut values = Vec::new();
        let mut present = Vec::new();
        for key in ["name", "description", "provider", "model", "effort"] {
            let value = js.get(input, key)?;
            present.push(Value::Bool(!js.is_undefined(&value)));
            values.push(value);
        }
        self.rows.borrow_mut().identity = values;
        Ok(Value::Array(present))
    }

    fn next(&self) -> JsResult<J, Value> {
        let js = self.js;
        let iterator = self.rows.borrow().iterator.clone().unwrap_or_else(|| js.undefined());
        let next = js.call(&iterator, "next", &[])?;
        let done = js.truthy(&js.get(&next, "done")?);
        if done {
            self.rows.borrow_mut().iterator = None;
        } else {
            let row = js.get(&next, "value")?;
            self.rows.borrow_mut().row = Some(row);
        }
        Ok(Value::Bool(!done))
    }

    fn tool_text(&self, row: &J::Value, name: &str) -> JsResult<J> {
        let js = self.js;
        let key = if name == "toolName" { "name" } else { "description" };
        if js.type_of(&js.get(row, key)?) == Type::String {
            self.text(js.get(row, key)?)
        } else {
            Ok(js.boolean(false))
        }
    }

    fn has_skills(&self, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let source = |key: &str| -> JsResult<J, f64> {
            let count = js.opt_get(&js.get(input, key)?, "length")?;
            Ok(js.numeric(&count).unwrap_or_default())
        };
        let present = inherit::reserves_skills(source("skills")?, || source("skillIds"))?;
        Ok(js.boolean(present))
    }

    fn valid_timeout(&self, row: &J::Value) -> JsResult<J> {
        let js = self.js;
        let valid = inherit::timeout(
            js.is_undefined(&js.get(row, "timeoutMs")?),
            || js.global_value("Number"),
            |number| Ok(js.truthy(&js.call(number, "isFinite", &[js.get(row, "timeoutMs")?])?)),
            |number| {
                let value = js.invoke(number, &js.undefined(), &[js.get(row, "timeoutMs")?])?;
                Ok(js.numeric(&value))
            },
        )?;
        Ok(js.boolean(valid))
    }
}

fn index(slot: &Value) -> Option<usize> {
    slot.as_u64().and_then(|slot| usize::try_from(slot).ok())
}
