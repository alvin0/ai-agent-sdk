//! Compare hook replacements using their JavaScript value and prototype shape.
use super::HostValue;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Replacement {
    pub(super) handle: HostValue,
    pub(super) shape: Shape,
}

#[derive(Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Shape {
    Undefined,
    Null,
    Boolean {
        value: bool,
    },
    Number {
        value: String,
    },
    String {
        value: String,
    },
    Date {
        value: String,
    },
    Array {
        length: u64,
        entries: BTreeMap<String, Shape>,
    },
    Object {
        null_prototype: bool,
        entries: BTreeMap<String, Shape>,
    },
    Opaque {
        handle: HostValue,
    },
}

impl Shape {
    pub(super) fn from_data(input: &serde_json::Value) -> Self {
        use serde_json::Value;
        match input {
            Value::Null => Self::Null,
            Value::Bool(value) => Self::Boolean { value: *value },
            Value::String(value) => Self::String { value: value.clone() },
            Value::Number(number) => Self::Number {
                value: number.as_f64().map_or_else(|| number.to_string(), |n| n.to_string()),
            },
            Value::Array(values) => Self::Array {
                length: u64::try_from(values.len()).unwrap_or(u64::MAX),
                entries: values
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (i.to_string(), Self::from_data(v)))
                    .collect(),
            },
            Value::Object(values) => Self::Object {
                null_prototype: false,
                entries: values.iter().map(|(k, v)| (k.clone(), Self::from_data(v))).collect(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Shape;

    #[test]
    fn structural_shape_retains_undefined_keys_sparse_indices_and_signed_zero() -> Result<(), serde_json::Error> {
        let pairs = [
            (
                r#"{"kind":"object","nullPrototype":false,"entries":{"value":{"kind":"undefined"}}}"#,
                r#"{"kind":"object","nullPrototype":false,"entries":{}}"#,
            ),
            (
                r#"{"kind":"array","length":1,"entries":{"0":{"kind":"undefined"}}}"#,
                r#"{"kind":"array","length":1,"entries":{}}"#,
            ),
            (r#"{"kind":"number","value":"-0"}"#, r#"{"kind":"number","value":"0"}"#),
        ];
        for (left, right) in pairs {
            let left: Shape = serde_json::from_str(left)?;
            let right: Shape = serde_json::from_str(right)?;
            assert_ne!(left, right);
        }
        Ok(())
    }
}
