use super::bounded_text;
use super::facade_constants::{CREDENTIAL_CAPABILITY_API_VERSION, CREDENTIAL_SOURCE_INVALID, CREDENTIAL_STORE_INVALID};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Map, Value, json};

pub(crate) enum Kind {
    Source,
    Store,
}

impl Kind {
    pub(crate) fn new(operation: &str) -> Self {
        if operation == "credentialStoreDefinition" {
            Self::Store
        } else {
            Self::Source
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Source => "credential-source",
            Self::Store => "credential-store",
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn operation(&self) -> &'static str {
        match self {
            Self::Source => "credentialSourceDefinition",
            Self::Store => "credentialStoreDefinition",
        }
    }

    pub(crate) fn fields(&self) -> &'static [(&'static str, usize)] {
        match self {
            Self::Source => &[("id", 256)],
            Self::Store => &[("id", 256), ("label", 1024)],
        }
    }

    pub(crate) fn methods(&self) -> &'static [&'static str] {
        match self {
            Self::Source => &["resolve"],
            Self::Store => &["read", "commit"],
        }
    }

    pub(crate) fn fault(&self) -> Value {
        let (code, message) = match self {
            Self::Source => (CREDENTIAL_SOURCE_INVALID, "Credential source definition is invalid"),
            Self::Store => (CREDENTIAL_STORE_INVALID, "Credential store definition is invalid"),
        };
        json!({"name":"AgentSdkError", "code":code, "message":message})
    }
}

pub(super) fn capture(operation: &str, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let kind = Kind::new(operation);
    capture_definition(&kind, host).map_err(|()| kind.fault())
}

fn capture_definition(kind: &Kind, host: &mut PolicyEffect<'_>) -> Result<Value, ()> {
    host("object", Value::Null).map_err(|_| ())?;
    let mut fields = Map::new();
    fields.insert("kind".into(), json!(kind.name()));
    fields.insert("apiVersion".into(), json!(CREDENTIAL_CAPABILITY_API_VERSION));
    for &(key, limit) in kind.fields() {
        let value = host("field", json!(key)).map_err(|_| ())?;
        bounded_text(&value, limit).ok_or(())?;
        fields.insert(key.into(), value);
    }
    for &name in kind.methods() {
        host("method", json!(name)).map_err(|_| ())?;
    }
    Ok(Value::Object(fields))
}
