use super::{DEFAULT_MAX_TOKENS, ENDPOINT_PATH, Translator, default_dialect, headers};
use crate::http::SseEvent;
use crate::model::WireError;
use crate::wire::codec::{encode, parse_input};
use serde_json::{Value, json};

const PROTOCOL_NAME: &str = "Anthropic Messages";

pub fn metadata_json() -> String {
    json!({
        "defaultDialect": default_dialect(),
        "endpointPath": ENDPOINT_PATH,
        "defaultMaxTokens": DEFAULT_MAX_TOKENS,
    })
    .to_string()
}

pub fn serialize_json(request: &str, dialect: &str) -> String {
    let result = (|| {
        super::request::encoded(
            &parse_input(request, PROTOCOL_NAME)?,
            &parse_input(dialect, PROTOCOL_NAME)?,
            true,
            |body| (body, false),
        )
    })();
    match result {
        Ok(body) => body,
        Err(error) => encode(Err(error)),
    }
}

pub fn headers_json(dialect: &str) -> String {
    encode(parse_input(dialect, PROTOCOL_NAME).map(|dialect| headers(&dialect)))
}

pub struct BindingTranslator {
    inner: Result<Translator, WireError>,
}

impl BindingTranslator {
    pub fn new(display_name: String, options: Option<&str>) -> Self {
        let controls = options
            .map(|data| parse_input::<Value>(data, PROTOCOL_NAME))
            .transpose();
        Self {
            inner: controls.map(|options| {
                let controls = options.as_ref();
                let json_output = controls.and_then(|value| value.get("jsonOutput")) == Some(&Value::Bool(true))
                    || controls
                        .and_then(|value| value.get("outputFormat"))
                        .and_then(|value| value.get("type"))
                        .and_then(Value::as_str)
                        == Some("json_schema");
                Translator::with_json_output(display_name, json_output)
            }),
        }
    }

    pub fn push(&mut self, event: Option<String>, data: String) -> String {
        encode(
            self.inner
                .as_mut()
                .map_err(|error| error.clone())
                .and_then(|translator| {
                    let chunks = translator.push(SseEvent { event, data })?;
                    Ok(json!({ "chunks": chunks, "terminal": translator.is_terminal() }))
                }),
        )
    }

    pub fn finish(&mut self) -> String {
        encode(
            self.inner
                .as_mut()
                .map_err(|error| error.clone())
                .and_then(|translator| translator.finish().map(Value::Array)),
        )
    }
}
