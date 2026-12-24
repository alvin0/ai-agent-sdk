mod result;
use super::{
    Js, JsResult, Type,
    sync_policy::{decode, encode, run, text},
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    if js.text(&js.get_static(args, "0")?).as_deref() == Some("result") {
        return result::validate(js, args);
    }
    if js.text(&js.get_static(args, "0")?).as_deref() == Some("resultFault") {
        return result_fault(js, args);
    }
    let mut effects = Request {
        js,
        request: js.get(args, "1")?,
        prepared: js.get(args, "2")?,
        hooks: js.get(args, "3")?,
        dimensions: js.undefined(),
        limit: js.undefined(),
        width: js.undefined(),
    };
    let output = run(
        js,
        (crate::leaf::dispatch, "embeddingPreDispatch", &Value::Null),
        |kind, payload| effects.effect(kind, payload),
    )?;
    if output.is_null() {
        return Ok(js.undefined());
    }
    let fault = decode(js, output)?;
    let error = js.construct(
        &js.get(&js.get(args, "3")?, "EmbeddingError")?,
        &[
            js.get(&fault, "message")?,
            js.get(&fault, "code")?,
            js.get(&fault, "facts")?,
        ],
    )?;
    Err(js.throw(error))
}

fn option<J: Js>(js: J, value: &J::Value) -> Value {
    if js.is_undefined(value) {
        Value::Null
    } else if let Some(number) = js.numeric(value).filter(|n| n.is_finite()) {
        json!(number)
    } else {
        json!("invalid")
    }
}

fn display<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    text(js, js.global_call("String", &[value])?)
}

struct Request<J: Js> {
    js: J,
    request: J::Value,
    prepared: J::Value,
    hooks: J::Value,
    dimensions: J::Value,
    limit: J::Value,
    width: J::Value,
}

impl<J: Js> Request<J> {
    fn effect(&mut self, kind: &str, payload: Value) -> JsResult<J, Value> {
        let js = self.js;
        let request = |key| js.get(&self.request, key);
        let prepared = |key| js.get(&self.prepared, key);
        let model = |key| js.get(&prepared("model")?, key);
        match kind {
            "purpose" => {
                if js.type_of(&request("purpose")?) == Type::String {
                    encode(js, request("purpose")?)
                } else {
                    Ok(Value::Null)
                }
            }
            "itemCount" => encode(js, js.get(&request("items")?, "length")?),
            // An item without text has length 0.
            "scanEmptyInput" => self.scan(request("items")?, js.undefined(), |length| length == 0.0),
            "scanOversizeInput" => {
                let limit = js.numeric(&self.limit).unwrap_or(f64::NAN);
                self.scan(request("items")?, self.prepared.clone(), move |tokens| tokens > limit)
            }
            "dimensions" => {
                self.dimensions = request("dimensions")?;
                Ok(option(js, &self.dimensions))
            }
            "dimensionText" => display(js, self.dimensions.clone()),
            "capability" => self.capability(payload.as_u64()),
            "compatible" => {
                let space = request("expectedSpace")?;
                let profile = request("expectedProfile")?;
                let value = if !js.is_undefined(&profile) {
                    super::embedding_facade::space(js, &[profile, prepared("profile")?], "embeddingSpaces")?
                } else if js.is_undefined(&space) {
                    js.boolean(true)
                } else {
                    super::embedding_facade::same_space(js, &space, &prepared("spaceId")?)?
                };
                encode(js, value)
            }
            "space" => encode(js, prepared("spaceId")?),
            "inputLimit" => {
                let capability = model("maxInputTokens")?;
                self.limit = if js.equal(&js.get(&capability, "state")?, &js.string("supported")) {
                    js.get(&capability, "value")?
                } else {
                    js.undefined()
                };
                Ok(json!(js.numeric(&self.limit)))
            }
            "limitText" => display(js, self.limit.clone()),
            "route" => encode(
                js,
                js.record(&[("provider", model("provider")?), ("model", model("id")?)])?,
            ),
            _ => Err(js.error("Error", "Unknown Core embedding validation effect")),
        }
    }

    /// The host reads the text length or the token estimate of each item.
    /// Its answer lists the index of every item this rule rejects.
    fn scan(&self, items: J::Value, prepared: J::Value, rejects: impl Fn(f64) -> bool + 'static) -> JsResult<J, Value> {
        let js = self.js;
        let rejects = js.function(move |[fact, _, _]| Ok(js.boolean(js.numeric(&fact).is_some_and(&rejects))))?;
        encode(js, js.call(&self.hooks, "scanItems", &[items, rejects, prepared])?)
    }

    fn capability(&mut self, kind: Option<u64>) -> JsResult<J, Value> {
        let js = self.js;
        let answer = match kind {
            Some(0) => {
                let dimensions = js.get(&js.get(&self.prepared, "model")?, "dimensions")?;
                let supported = js.equal(&js.get(&dimensions, "state")?, &js.string("supported"));
                if supported {
                    self.width = dimensions;
                }
                supported
            }
            Some(1) => js.truthy(&js.call(
                &js.get(&self.width, "value")?,
                "includes",
                std::slice::from_ref(&self.dimensions),
            )?),
            Some(2) => js.equal(&js.get(&self.request, "truncation")?, &js.string("allow")),
            Some(3) => js.equal(
                &js.opt_get(&js.get(&self.request, "truncationSupport")?, "state")?,
                &js.string("unsupported"),
            ),
            _ => false,
        };
        Ok(Value::Bool(answer))
    }
}

fn result_fault<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    use crate::embedding::errors;
    let field = |key| js.get_static(args, key);
    let batch = field("1")?;
    let shown =
        |key| -> JsResult<J, String> { Ok(js.text(&js.global_call("String", &[field(key)?])?).unwrap_or_default()) };
    let kind = js.text(&field("3")?).unwrap_or_default();
    let (code, message) = match kind.as_str() {
        "count" => (
            errors::VECTOR_COUNT_MISMATCH,
            format!("Provider returned {} vectors for {} inputs", shown("5")?, shown("6")?),
        ),
        "index" => (
            errors::VECTOR_INDEX_INVALID,
            "Provider returned a duplicate, missing or out-of-range vector index".into(),
        ),
        "array" => (
            errors::RESPONSE_MALFORMED,
            "Provider returned a vector whose values are not an array".into(),
        ),
        "value" => (
            errors::VECTOR_VALUE_INVALID,
            "Provider returned a vector containing a non-finite value".into(),
        ),
        "width" => (
            errors::VECTOR_DIMENSIONS_MISMATCH,
            format!(
                "Provider returned a {}-dimensional vector, expected {}",
                shown("5")?,
                shown("6")?
            ),
        ),
        "truncated" => (
            errors::RESPONSE_MALFORMED,
            "Provider reported truncation although truncation was rejected".into(),
        ),
        _ => return Err(js.error("TypeError", "Unknown vector observation")),
    };
    let facts = js.record_static(&[
        ("provider", js.get_static(&batch, "provider")?),
        ("model", js.get_static(&batch, "model")?),
    ])?;
    let indexes = field("4")?;
    if !js.is_undefined(&indexes) {
        js.define(&facts, "itemIndexes", &indexes)?;
    }
    if kind == "width" {
        js.define(&facts, "limit", &field("6")?)?;
    }
    js.construct(&field("2")?, &[js.string(&message), js.string(code), facts])
}
