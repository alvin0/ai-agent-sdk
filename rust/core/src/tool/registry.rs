//! Registry and filtered catalog decisions shared by host adapters.

use super::limits::{DUPLICATE_TOOL, UNKNOWN_TOOL_FILTER};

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
struct Entry(String, bool, bool, bool, Option<f64>, bool);

impl Entry {
    fn invalid_field(&self) -> Option<&'static str> {
        match self {
            Entry(name, ..) if name.is_empty() => Some("name"),
            Entry(_, false, ..) => Some("description"),
            Entry(_, _, false, ..) => Some("parameters"),
            Entry(_, _, _, false, ..) => Some("execute"),
            Entry(_, _, _, _, Some(timeout), _) if !timeout.is_finite() || *timeout <= 0.0 => Some("timeoutMs"),
            _ => None,
        }
    }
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
    let mut seen = std::collections::HashSet::with_capacity(rows.len());
    for row in &rows {
        if let Some(field) = row.invalid_field() {
            let message = super::result::registry_field(&json!({"field":field,"name":row.0}));
            return json!(["INVALID_TOOL", message]).to_string();
        }
        if row.5 || !seen.insert(&row.0) {
            let error = RegistryError::Duplicate;
            let (prefix, suffix) = error.message_parts();
            return json!([error.code(), format!("{prefix}{}{suffix}", row.0)]).to_string();
        }
    }
    String::new()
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
