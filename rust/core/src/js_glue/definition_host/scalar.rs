//! Definitions without host-backed fields need neither iterators nor policy
//! continuations. User strings stay in the snapshot, even lone surrogates.
//! Only trusted field names and SDK defaults enter the materializer packet.
use super::{Js, JsResult};
use crate::{
    agent_definition::definition::FIELDS,
    agent_mode::definition::valid_units,
    memory::config::{DEFAULT_INJECTED, DEFAULT_LIMITS},
    skill::tool_options::OPTIONS,
};
use std::sync::OnceLock;

// Prepared once per addon or WASM instance. No host references or input
// data live in the layout. Every materialization creates fresh arrays.
struct Column {
    key: &'static str,
    value: String,
    reference: String,
    fallback: Option<(String, String)>,
}

fn layout() -> &'static [Column] {
    static LAYOUT: OnceLock<Vec<Column>> = OnceLock::new();
    LAYOUT.get_or_init(|| FIELDS.iter().map(|&(key, _, default)| column(key, default)).collect())
}

pub(in crate::js_glue) fn install() {
    let _ = layout();
}

fn column(key: &'static str, default: Option<&str>) -> Column {
    let fixed = match key {
        "tools" | "nativeTools" | "skills" | "contextSections" => Some("[]".to_owned()),
        "skillOptions" => Some(settings(
            OPTIONS
                .iter()
                .filter(|row| row.0 != "operationTimeoutMs")
                .map(|row| (row.0, row.1)),
        )),
        "memory" => {
            let limits = settings(DEFAULT_LIMITS);
            Some(format!(
                r#"{{"autoCaptureObjective":true,"maxInjectedChars":{DEFAULT_INJECTED},{},"seed":[]}}"#,
                &limits[1..limits.len() - 1]
            ))
        }
        _ => None,
    };
    let field = |literal: &str| format!(r#""{key}":{literal},"#);
    let borrow = |source: &str| format!(r#"["{key}",0,"{source}"],"#);
    let reference = if fixed.is_some() { String::new() } else { borrow(key) };
    let fallback = default.map(|s| {
        if s == "id" {
            (field("null"), borrow(s))
        } else {
            (field(&format!(r#""{s}""#)), String::new())
        }
    });
    Column {
        key,
        value: field(fixed.as_deref().unwrap_or("null")),
        reference,
        fallback,
    }
}

fn settings(items: impl IntoIterator<Item = (&'static str, u32)>) -> String {
    let fields = items
        .into_iter()
        .map(|(key, n)| format!(r#""{key}":{n}"#))
        .collect::<Vec<_>>();
    format!("{{{}}}", fields.join(","))
}

pub(super) fn define<J: Js>(js: J, api: &J::Value, input: &J::Value, data: &str) -> JsResult<J, Option<J::Value>> {
    let Some((packet, compaction)) = packet(data) else {
        return Ok(None);
    };
    if !compaction {
        let resolved = js.call_static(api, "resolveCompactionConfig", &[js.undefined()])?;
        js.set_static(input, "compaction", &resolved)?;
    }
    let inputs = js.array(std::slice::from_ref(input))?;
    js.call_static(api, "materialize", &[js.string(&packet), inputs])
        .map(Some)
}

fn packet(data: &str) -> Option<(String, bool)> {
    let mut pairs = data.split('\0');
    let mut present = Vec::new();
    while let Some(key) = pairs.next() {
        let value = pairs.next()?;
        let accepted = match key {
            "id" | "name" | "description" | "provider" | "model" | "effort" | "instructions" => {
                let text = value.strip_prefix('s')?;
                valid_units(text.encode_utf16(), key == "id")
            }
            "mode" | "commentary" | "toolChoice" => value.starts_with('s'),
            "maxTurns" | "maxToolCalls" => value == "sauto",
            "compaction" => value == "false",
            _ => false,
        };
        if !accepted {
            return None;
        }
        present.push(key);
    }
    if !present.contains(&"id") || !present.contains(&"instructions") {
        return None;
    }
    let mut fields = String::with_capacity(1536);
    fields.push_str("[{");
    let mut refs = String::with_capacity(512);
    for col in layout() {
        let (field, reference) = match &col.fallback {
            Some((literal, source)) if !present.contains(&col.key) => (literal, source),
            _ => (&col.value, &col.reference),
        };
        fields.push_str(field);
        refs.push_str(reference);
    }
    fields.pop();
    refs.pop();
    fields.push_str("},true,[");
    fields.push_str(&refs);
    fields.push_str("]]");
    Some((fields, present.contains(&"compaction")))
}
