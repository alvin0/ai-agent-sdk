use super::*;
use crate::team::result_page;

pub(super) fn call(op: &str, input: &Value, host: &mut Effect<'_>) -> Reply {
    match op {
        "result.metadata" => Ok(metadata(None)),
        "result.parse" => {
            if input != true {
                return Err(Fault::new("TypeError", "get_agent_result arguments must be an object"));
            }
            result_page::parse(&mut |key, _| host(key, json!(key)))
        }
        "result.read" => {
            let outcome = host("outcome", NIL)?;
            let serialized = if outcome.is_null() {
                NIL
            } else {
                host("structured", NIL)?
            };
            result_page::fields(input, &outcome, &serialized, &outcome).map(Value::Object)
        }
        _ => Err(error("Unknown result page operation")),
    }
}

pub(in crate::team) fn metadata(description: Option<&str>) -> Value {
    json!({
        "name":"get_agent_result","budgetExempt":true,
        "description":description.unwrap_or(concat!(
            "Fetch a capped page of retained output (default 6 KiB, maximum 16 KiB). ",
            "Follow page.nextOffset with the same field to read more. Fields: text, structured, error. ",
            "This explicit read may repeat previously delivered output.",
        )),
        "parameters":tools::schema(json!({
            "target":{"type":"string"},
            "field":{"type":"string","enum":["text","structured","error"]},
            "offset":{"type":"integer","minimum":0},
            "maxBytes":{"type":"integer","minimum":256,"maximum":16384},
        }),&["target"]),
    })
}
