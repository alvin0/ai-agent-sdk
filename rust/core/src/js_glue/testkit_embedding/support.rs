use super::{Case, Js, JsResult, Scope, Type, promise};
use crate::js_glue::callback::bind_callback;

pub(super) fn dispatch<J: Js>(case: Case<J>, operation: &str, args: J::Value) -> JsResult<J> {
    let js = case.js;
    match operation {
        "codeOf" => property(js, &js.get(&args, "0")?, "code"),
        "messageOf" => property(js, &js.get(&args, "0")?, "message"),
        "rejectionOf" | "settled" => {
            let value = js.get(&args, "0")?;
            let timeout = js.get(&args, "1")?;
            let label = js.get(&args, "2")?;
            let rejection = operation == "rejectionOf";
            promise(js, |scope| async move {
                let label = if rejection { Some(label) } else { None };
                case.outcome(&scope, (value, timeout), label).await
            })
        }
        "recordingStore" => case.recording_store(),
        "byteLength" => {
            let encoder = js.new_instance("TextEncoder", &[])?;
            let bytes = js.call(&encoder, "encode", &[js.get(&args, "0")?])?;
            js.get(&bytes, "byteLength")
        }
        "groupBySignature" => group_by_signature(js, &js.get(&args, "0")?),
        _ => Err(js.error("TypeError", "Unknown embedding check support operation")),
    }
}

pub(super) fn property<J: Js>(js: J, value: &J::Value, field: &str) -> JsResult<J> {
    let code = field == "code";
    if js.type_of(value) == Type::Object {
        match js.get(value, field) {
            Ok(field) if js.type_of(&field) == Type::String && (!code || js.truthy(&field)) => return Ok(field),
            Err(error) => {
                js.caught(error)?;
                if code {
                    return Ok(js.string("UNREADABLE"));
                }
            }
            _ => {}
        }
    }
    Ok(js.string(if code { "UNKNOWN" } else { "" }))
}

fn group_by_signature<J: Js>(js: J, dispatches: &J::Value) -> JsResult<J> {
    let groups = js.new_instance("Map", &[])?;
    for row in js.elements(dispatches)? {
        let indexes = js.call(&js.global_value("Array")?, "from", &[js.get(&row, "itemIndexes")?])?;
        let key = js.call(&indexes, "join", &[js.string(",")])?;
        let group = js.call(&groups, "get", std::slice::from_ref(&key))?;
        let group = if js.nullish(&group) { js.array(&[])? } else { group };
        js.call(&group, "push", &[row])?;
        js.call(&groups, "set", &[key, group])?;
    }
    Ok(groups)
}

impl<J: Js> Case<J> {
    pub(super) async fn outcome(
        &self,
        scope: &Scope<J>,
        (value, timeout): (J::Value, J::Value),
        label: Option<J::Value>,
    ) -> JsResult<J> {
        let js = self.js;
        match scope.wait_result(self.invoke("within", &[value, timeout])).await {
            Ok(_) => {
                if let Some(label) = label {
                    self.protect(crate::testkit::embedding_case::fault(
                        false,
                        &format!("{} unexpectedly succeeded", self.string(label)?),
                    ))?;
                }
                Ok(js.undefined())
            }
            Err(error) => {
                let value = js.caught(error)?;
                if js.is_instance(&value, &js.get(&self.hooks, "ConformanceTimeoutError")?)? {
                    return Err(js.throw(value));
                }
                Ok(if label.is_some() { value } else { js.undefined() })
            }
        }
    }

    pub(super) fn recording_store(&self) -> JsResult<J> {
        let js = self.js;
        let entries = js.new_instance("Map", &[])?;
        let writes = js.array(&[])?;
        let data = js.record(&[("entries", entries.clone()), ("writes", writes.clone())])?;
        let get = bind_callback(js, &entries, move |[entries, key, _]| js.call(&entries, "get", &[key]))?;
        let set = bind_callback(js, &data, move |[data, key, entry]| {
            js.call(&js.get(&data, "entries")?, "set", &[key.clone(), entry])?;
            js.call(&js.get(&data, "writes")?, "push", &[key])?;
            Ok(js.undefined())
        })?;
        let written = bind_callback(js, &writes, move |[writes, _, _]| js.call(&writes, "slice", &[]))?;
        js.record(&[("get", get), ("set", set), ("written", written)])
    }
}
