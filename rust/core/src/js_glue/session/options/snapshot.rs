use crate::js_glue::{
    Js, JsResult, Type,
    sync_policy::{at, encode, run, text},
};
use serde_json::{Value, json};

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(super) fn check<J: Js>(js: J, snapshot: J::Value, args: &J::Value) -> JsResult<J> {
    let input = encode(
        js,
        js.record_static(&[
            ("expectedAgentId", js.get_static(args, "2")?),
            ("maxActivatedSkills", js.get_static(args, "3")?),
        ])?,
    )?;
    let reference = js.get_static(args, "4")?;
    let mut scan = Scan {
        js,
        snapshot,
        reference,
        skills: js.undefined(),
        activation: js.undefined(),
        resource: js.undefined(),
    };
    run(
        js,
        (crate::agent_definition::policy, "sessionSnapshot", &input),
        |effect, payload| scan.effect(effect, payload),
    )?;
    Ok(js.undefined())
}

struct Scan<J: Js> {
    js: J,
    snapshot: J::Value,
    reference: J::Value,
    skills: J::Value,
    activation: J::Value,
    resource: J::Value,
}

impl<J: Js> Scan<J> {
    fn effect(&mut self, effect: &str, payload: Value) -> JsResult<J, Value> {
        let js = self.js;
        let read = |key| js.get(&self.snapshot, key);
        match effect {
            "version" => Ok(
                if js.type_of(&self.snapshot) == Type::Object && js.equal(&read("version")?, &js.number(1.0)) {
                    json!(1)
                } else {
                    Value::Null
                },
            ),
            "readSnapshot" => text(js, at(js, &self.snapshot, payload)?),
            "displayAgent" => text(js, js.global_call("String", &[read("agentId")?])?),
            "hasSkills" => Ok(Value::Bool(!js.is_undefined(&read("skills")?))),
            "skillCount" => {
                let skills = read("skills")?;
                if !self.record(&skills)? || !js.is_array(&js.get_static(&skills, "activated")?)? {
                    return Ok(Value::Null);
                }
                self.skills = skills;
                encode(js, js.get_static(&js.get_static(&self.skills, "activated")?, "length")?)
            }
            "activation" => self.activation(payload),
            "checkReference" => {
                js.invoke(&self.reference, &js.undefined(), std::slice::from_ref(&self.activation))?;
                Ok(Value::Null)
            }
            "activationRead" => text(js, at(js, &self.activation, payload)?),
            "resourceKind" => {
                let value = js.get_static(&self.activation, "resourceBase")?;
                if js.is_undefined(&value) {
                    return Ok(Value::Null);
                }
                if !self.record(&value)? {
                    return Ok(Value::Bool(false));
                }
                self.resource = value;
                text(js, js.global_call("String", &[js.get_static(&self.resource, "kind")?])?)
            }
            "resourceValue" => text(js, js.get_static(&self.resource, "value")?),
            _ => Err(js.error("Error", "Unknown agent session snapshot effect")),
        }
    }

    fn activation(&mut self, index: Value) -> JsResult<J, Value> {
        let js = self.js;
        let value = at(js, &js.get_static(&self.skills, "activated")?, index)?;
        if !self.record(&value)? {
            return Ok(json!("invalid"));
        }
        self.activation = value;
        let descriptor = js.call_static(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[self.activation.clone(), js.string("catalogRevision")],
        )?;
        Ok(json!(if js.is_undefined(&descriptor) {
            "legacy"
        } else {
            "reference"
        }))
    }

    fn record(&self, value: &J::Value) -> JsResult<J, bool> {
        Ok(self.js.type_of(value) == Type::Object && !self.js.is_array(value)?)
    }
}
