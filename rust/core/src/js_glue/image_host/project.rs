use super::{Images, Js, JsResult, Type, at, index};
use crate::js_glue::agent::overlay;

impl<J: Js> Images<J> {
    pub(super) fn project(&self, source: J::Value, (limit, op): (J::Value, J::Value)) -> JsResult<J> {
        self.project_as("output", source, (limit, op))
    }

    pub(super) fn project_as(&self, name: &str, source: J::Value, (limit, op): (J::Value, J::Value)) -> JsResult<J> {
        let js = self.js;
        let parts = self.effects(source)?;
        let output = self.api("agentPolicy", &[op, limit, js.get(&parts, "effect")?])?;
        let value = at(js, &js.get(&parts, "values")?, &js.get(&output, "slot")?)?;
        self.result(name, value, &output)
    }

    pub(super) fn effects(&self, source: J::Value) -> JsResult<J> {
        let js = self.js;
        let values = js.array(&[source])?;
        let slots = values.clone();
        let images = self.clone();
        let effect =
            js.function(move |[name, input, _]| images.effect(&slots, &js.text(&name).unwrap_or_default(), &input))?;
        js.record(&[("values", values), ("effect", effect)])
    }

    fn effect(&self, values: &J::Value, name: &str, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "inspect" => inspect(js, &at(js, values, input)?),
            "eventKind" => js.get(&at(js, values, input)?, "kind"),
            "isArray" => Ok(js.boolean(js.is_array(&at(js, values, input)?)?)),
            "values" | "arraySlots" => self.slots(values, at(js, values, input)?, name == "arraySlots"),
            "field" => self.field(values, input),
            "replaceImage" => {
                let result = self.placeholder(at(js, values, input)?)?;
                js.array(&[
                    index(js, values, js.get(&result, "placeholder")?)?,
                    js.get(&result, "delta")?,
                ])
            }
            "updateObject" | "updateBlock" | "updateArray" => self.update(values, name, input),
            _ => Err(js.error("Error", "Unexpected history image effect")),
        }
    }

    fn field(&self, values: &J::Value, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = js.get(input, "0")?;
        if js.equal(&owner, &js.null()) {
            return Ok(js.null());
        }
        let row = at(js, values, &owner)?;
        if js.nullish(&row) {
            return Ok(js.null());
        }
        index(js, values, at(js, &row, &js.get(input, "1")?)?)
    }

    fn slots(&self, values: &J::Value, array: J::Value, indexed: bool) -> JsResult<J> {
        let js = self.js;
        let out = js.array(&[])?;
        let slots = values.clone();
        let rows = out.clone();
        let add = js.function(move |[value, position, _]| {
            let slot = index(js, &slots, value)?;
            if indexed {
                js.call(&rows, "push", &[js.array(&[position, slot])?])
            } else {
                Ok(slot)
            }
        })?;
        if indexed {
            js.call(&array, "map", &[add])?;
            Ok(out)
        } else {
            js.call(&js.global_value("Array")?, "from", &[array, add])
        }
    }

    fn update(&self, values: &J::Value, name: &str, input: &J::Value) -> JsResult<J> {
        let js = self.js;
        let owner = at(js, values, &js.get(input, "0")?)?;
        let changes = js.get(input, "1")?;
        let result = match name {
            "updateObject" => {
                let result = overlay(js, owner, &[])?;
                let changed = self.changed(values, &changes)?;
                js.spread(&result, changed)?;
                result
            }
            "updateBlock" => {
                let result = overlay(js, owner, &[])?;
                let children = js.call(&js.global_value("Array")?, "from", &[at(js, values, &changes)?])?;
                js.set(&result, "content", &children)?;
                result
            }
            _ => self.replace_slots(values, &owner, changes)?,
        };
        index(js, values, self.freeze(result)?)
    }

    fn changed(&self, values: &J::Value, changes: &J::Value) -> JsResult<J> {
        let js = self.js;
        let pairs = js
            .elements(changes)?
            .iter()
            .map(|row| js.array(&[js.get(row, "0")?, at(js, values, &js.get(row, "1")?)?]))
            .collect::<JsResult<J, Vec<_>>>()?;
        js.call(&js.global_value("Object")?, "fromEntries", &[js.array(&pairs)?])
    }

    fn replace_slots(&self, values: &J::Value, owner: &J::Value, changes: J::Value) -> JsResult<J> {
        let js = self.js;
        let replacements = js.new_instance("Map", &[changes])?;
        let values = values.clone();
        let map = js.function(move |[value, position, _]| {
            if js.truthy(&js.call(&replacements, "has", std::slice::from_ref(&position))?) {
                at(js, &values, &js.call(&replacements, "get", &[position])?)
            } else {
                Ok(value)
            }
        })?;
        js.call(owner, "map", &[map])
    }
}

fn inspect<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if js.is_array(value)? {
        return Ok(js.string("array"));
    }
    if js.type_of(value) != Type::Object {
        return Ok(js.string("scalar"));
    }
    let kind = js.get(value, "type")?;
    Ok(match js.type_of(&kind) {
        Type::Undefined => js.string("container"),
        Type::String => kind,
        _ => js.boolean(false),
    })
}
