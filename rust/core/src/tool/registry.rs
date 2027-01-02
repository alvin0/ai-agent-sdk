//! Registry and filtered catalog decisions shared by host adapters.

use super::limits::{DUPLICATE_TOOL, INVALID_TOOL, UNKNOWN_TOOL_FILTER};

/// Error codes for atomic registration and construction of filtered catalogs.
pub struct ToolRegistryErrorCodes {
    /// A name was already present or repeated within the batch.
    pub duplicate_tool: &'static str,
    /// A required field was malformed or missing.
    pub invalid_tool: &'static str,
    /// An allow or deny list referred to a missing tool.
    pub unknown_tool_filter: &'static str,
}

/// Stable error codes returned by the tool registry.
pub const TOOL_REGISTRY_ERROR_CODES: ToolRegistryErrorCodes = ToolRegistryErrorCodes {
    duplicate_tool: DUPLICATE_TOOL,
    invalid_tool: INVALID_TOOL,
    unknown_tool_filter: UNKNOWN_TOOL_FILTER,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistryError {
    Duplicate,
    UnknownFilter,
}

impl RegistryError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Duplicate => DUPLICATE_TOOL,
            Self::UnknownFilter => UNKNOWN_TOOL_FILTER,
        }
    }

    /// Format a failure with the name from the registration or filter.
    pub fn message(self, name: &str) -> String {
        let (left, right) = self.message_parts();
        format!("{left}{name}{right}")
    }

    pub fn message_parts(self) -> (&'static str, &'static str) {
        match self {
            Self::Duplicate => ("a tool named \"", "\" is already registered"),
            Self::UnknownFilter => ("tool filter names \"", "\", which is not registered"),
        }
    }
}

pub fn exposed(denied: bool, allowed: Option<bool>) -> bool {
    !denied && allowed != Some(false)
}

// One row per host function. Closures and schemas remain opaque host references.
#[derive(serde::Deserialize)]
pub(crate) struct Entry(pub String, pub bool, pub bool, pub bool, pub Option<f64>, pub bool);

#[derive(Clone, Copy)]
pub(crate) enum Field {
    Name,
    Description,
    Parameters,
    Execute,
    Timeout,
}

impl Field {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Description => "description",
            Self::Parameters => "parameters",
            Self::Execute => "execute",
            Self::Timeout => "timeoutMs",
        }
    }
}

pub(crate) fn validate<E>(
    mut check: impl FnMut(Field) -> Result<bool, E>,
    invalid: impl FnOnce(&'static str) -> Result<(), E>,
) -> Result<(), E> {
    use Field::{Description, Execute, Name, Parameters, Timeout};
    for field in [Name, Description, Parameters, Execute, Timeout] {
        if !check(field)? {
            return invalid(field.key());
        }
    }
    Ok(())
}

impl Entry {
    fn validate(&self) -> Result<(), (&'static str, String)> {
        validate(
            |field| {
                Ok(match field {
                    Field::Name => !self.0.is_empty(),
                    Field::Description => self.1,
                    Field::Parameters => self.2,
                    Field::Execute => self.3,
                    Field::Timeout => self.4.is_none_or(|value| value.is_finite() && value > 0.0),
                })
            },
            |field| {
                Err((
                    INVALID_TOOL,
                    super::result::registry_message(field, &self.0).unwrap_or_default(),
                ))
            },
        )
    }
}

pub(crate) fn check_filter<T, E>(
    names: impl Iterator<Item = T>,
    mut known: impl FnMut(&T) -> Result<bool, E>,
    unknown: impl FnOnce(RegistryError, T) -> E,
) -> Result<(), E> {
    for item in names {
        if !known(&item)? {
            return Err(unknown(RegistryError::UnknownFilter, item));
        }
    }
    Ok(())
}

/// Validate all rows in registration order before the host commits any references.
/// The last flag is membership in the live map before this batch.
pub fn validate_batch(packet: &str) -> String {
    crate::js_json_utf16::decode_with(validate_protected(&crate::js_json_utf16::encode(packet)), true)
}

fn validate_protected(packet: &str) -> String {
    use serde_json::json;
    let Ok(rows) = serde_json::from_str::<Vec<Entry>>(packet) else {
        return json!(["INVALID_TOOL", "Invalid tool registration packet"]).to_string();
    };
    match admit(rows) {
        Ok(()) => String::new(),
        Err(failure) => json!(failure).to_string(),
    }
}

pub(crate) fn admit(rows: impl IntoIterator<Item = Entry>) -> Result<(), (&'static str, String)> {
    let mut seen = std::collections::HashSet::new();
    for row in rows {
        row.validate()?;
        if row.5 || !seen.insert(row.0.clone()) {
            let error = RegistryError::Duplicate;
            return Err((error.code(), error.message(&row.0)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod batch_tests {
    use super::*;

    #[test]
    fn registration_checks_each_row_before_duplicates() {
        let first = r#"["a",true,true,true,null,false]"#;
        let duplicate = format!("[{first},{first}]");
        assert!(validate_batch(&format!("[{first}]")).is_empty());
        assert!(validate_batch(&duplicate).contains(RegistryError::Duplicate.code()));
        assert!(validate_batch(r#"[["a",true,true,true,1,true]]"#).contains(RegistryError::Duplicate.code()));
        for row in [
            r#"["",true,true,true,1,true]"#,
            r#"["a",false,true,true,1,true]"#,
            r#"["a",true,false,true,1,true]"#,
            r#"["a",true,true,false,1,true]"#,
            r#"["a",true,true,true,0,true]"#,
            "null",
        ] {
            assert!(validate_batch(&format!("[{first},{row}]")).contains("INVALID_TOOL"));
        }
    }
}
