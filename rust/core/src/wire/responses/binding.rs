use super::{ENDPOINT_PATH, Translator, WireError, default_dialect, serialize};
use crate::http::SseEvent;
use crate::model::{ModelErrorCode, OutputFormat, ToolDefinition};
use serde_json::json;

pub fn metadata_json() -> String {
    json!({ "defaultDialect": default_dialect(), "endpointPath": ENDPOINT_PATH }).to_string()
}

pub fn serialize_json(request: &str, dialect: &str) -> String {
    match (|| serialize(&parse(request)?, &parse(dialect)?))() {
        Ok(body) => crate::wire::codec::body_envelope(&body),
        Err(error) => super::stringify(&json!({ "error": error })),
    }
}

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct StreamOptions {
    output_format: Option<OutputFormat>,
    tools: Option<Vec<ToolDefinition>>,
}

pub struct BindingTranslator {
    inner: Result<Translator, WireError>,
}

impl BindingTranslator {
    pub fn new(display_name: String, request: Option<&str>) -> Self {
        let options = request.map(parse::<StreamOptions>).transpose();
        Self {
            inner: options.map(|options| {
                let options = options.unwrap_or_default();
                Translator::with_controls(display_name, options.output_format.as_ref(), options.tools.as_deref())
            }),
        }
    }

    pub fn push(&mut self, event: Option<String>, data: String) -> String {
        encode(|| {
            let inner = self.translator()?;
            let chunks = inner.push(SseEvent { event, data })?;
            Ok(json!({ "chunks": chunks, "terminal": inner.is_terminal() }))
        })
    }

    pub fn finish(&mut self) -> String {
        encode(|| self.translator()?.finish())
    }

    fn translator(&mut self) -> Result<&mut Translator, WireError> {
        self.inner.as_mut().map_err(|error| error.clone())
    }
}

fn parse<T: serde::de::DeserializeOwned>(json: &str) -> Result<T, WireError> {
    serde_json::from_str(&super::utf16::encode(json)).map_err(|error| {
        WireError::new(
            ModelErrorCode::InvalidRequest,
            format!("Invalid Responses codec input: {error}"),
        )
    })
}

fn encode<T: serde::Serialize>(operation: impl FnOnce() -> Result<T, WireError>) -> String {
    let result = match operation() {
        Ok(value) => json!({ "value": value }),
        Err(error) => json!({ "error": error }),
    };
    super::stringify(&result)
}
