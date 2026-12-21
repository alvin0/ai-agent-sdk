//! Admission of already detached runtime configurations. Callbacks and
//! header values never enter the plan. Header slots are request-local.
use super::{Fault, Host, configuration, headers};
use serde_json::{Map, Value, json};

pub(crate) struct Installed {
    bounds: Value,
    transport: Vec<String>,
}

impl Installed {
    pub(crate) fn compile(packet: &Value) -> Result<(Self, Value), Fault> {
        let fields = &packet["fields"];
        let mut host = Host(&mut |_, _| Err(Fault::type_error("Unexpected provider configuration effect")));
        let input = json!([fields]);
        let mut snapshot = configuration::dispatch("configuration", &input, &mut host)?;
        if let Some(values) = snapshot.as_object_mut() {
            values.remove("auth");
            values.remove("baseUrl");
        }
        let size = json!([
            null,
            snapshot.get("maxCatalogModels"),
            snapshot.get("maxCatalogBytes"),
            true
        ]);
        configuration::dispatch(
            "boundedCatalog",
            &size,
            &mut Host(&mut |key, _| Ok(packet[key].clone())),
        )?;
        let mut bounds = configuration::dispatch("connectionOptions", &input, &mut host)?;
        super::super::put(
            &mut bounds,
            "baseUrl",
            json!(super::string(fields.get("baseUrl")).trim_end_matches('/')),
        );
        let transport = serde_json::from_value(packet["transport"].clone())
            .map_err(|_| Fault::type_error("Invalid transport fields"))?;
        Ok((Self { bounds, transport }, snapshot))
    }

    /// Public headers must be admitted before the credential callback runs.
    /// The returned slot map belongs to this invocation, including on overlap.
    pub(crate) fn public(&self, packet: &Value) -> Result<Value, Fault> {
        let mut output = Map::new();
        for (slot, name) in self.transport.iter().enumerate() {
            headers::ownership(name, "transport")?;
            output.insert(name.clone(), json!(slot));
        }
        for pair in packet.as_array().into_iter().flatten() {
            let name = super::string(pair.get(0));
            headers::ownership(name, "endpoint")?;
            output.insert(name.to_owned(), pair[1].clone());
        }
        Ok(Value::Object(output))
    }

    pub(crate) fn finish(&self, mut public: Value, credential: &Value) -> Result<Value, Fault> {
        if !public.is_object() {
            return Err(Fault::type_error("Invalid public header slots"));
        }
        let mut layer = Map::new();
        for row in credential.as_array().into_iter().flatten() {
            let name = super::string(row.get(0));
            headers::insert(&mut layer, name.to_owned(), row[1].clone(), row[2].as_u64())?;
        }
        let mut sensitive = Vec::with_capacity(layer.len());
        for (name, slot) in layer {
            headers::ownership(&name, "auth")?;
            super::super::put(&mut public, &name, slot);
            sensitive.push(name);
        }
        Ok(json!([self.bounds, public, sensitive]))
    }
}
