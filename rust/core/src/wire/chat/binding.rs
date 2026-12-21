use super::{
    StreamOptions, Translator, WireError, default_dialect, endpoint_path, errors, invalid, json_answer_from_reasoning,
    nonempty, parse_wire, serialize, stringify,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

/// Encode the portable JSON reply used by Cargo callers of the wire codec.
pub fn serialize_json(request: &str, dialect: &str) -> String {
    encode(parse(request).and_then(|request| serialize(&request, &parse(dialect)?)))
}

/// Successful packets are the exact provider request body.
pub fn serialize_body(request: &str, dialect: &str) -> String {
    encode_body(request, dialect, |input| input.decode(false))
}

/// JS supplies JSON.stringify packets. Schema keys and numbers are already
/// in JS order and spelling, so keep validated raw fragments until output.
pub fn serialize_js_body(request: &str, dialect: &str) -> String {
    encode_body(request, dialect, |input| input.decode(true))
}

/// Project a JS object with host-owned strings represented by integer slots.
pub fn project_js_object(request: &str, dialect: &str) -> String {
    encode_body(request, dialect, super::input::Input::project)
}

fn encode_body(
    request: &str,
    dialect: &str,
    decode: impl FnOnce(super::input::Input) -> serde_json::Result<super::input::Request>,
) -> String {
    let result = (|| {
        let incoming = decode(parse(request)?).map_err(input_error)?;
        let dialect = parse(dialect)?;
        super::request::body(&incoming, &dialect, request.len())
    })();
    match result {
        Ok(body) => body,
        Err(error) => format!("!{}", stringify(&json!(error))),
    }
}

/// Stateless operations used by the JavaScript facade.
pub fn operation_json(operation: &str, input: &str) -> String {
    encode(parse::<Value>(input).and_then(|input| operation_value(operation, &input)))
}

fn operation_value(operation: &str, input: &Value) -> Result<Value, WireError> {
    let get_text = |key| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let get_number = |key| input.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let result = match operation {
        "metadata" => default_dialect(),
        "endpointPath" => endpoint_path(input).map_or_else(|| json!({}), |path| json!({"path":path})),
        "jsonAnswer" => json!(input.as_str().and_then(json_answer_from_reasoning)),
        "errorCode" => json!(errors::error_code(
            get_text("status").parse().unwrap_or(f64::NAN),
            get_text("detail")
        )),
        "contentFiltered" => json!(errors::is_content_filtered(input.as_str().unwrap_or_default())),
        "parseError" => json!(errors::parse_body(input.as_str().unwrap_or_default())),
        "httpError" => errors::http_error(input),
        "streamError" => json!(errors::stream_error(
            input.get("body").unwrap_or(&Value::Null),
            get_text("displayName")
        )),
        "transportError" => json!(errors::transport_error(
            get_text("name"),
            nonempty(input.get("message")),
            get_text("fallback")
        )),
        "retryAfter" => json!(errors::retry_after(
            input.get("value").and_then(Value::as_str),
            input.get("parsedDate").and_then(Value::as_f64),
            get_number("now")
        )),
        "requestId" => json!(errors::request_id(input)),
        "think" => think(input)?,
        _ => return Err(invalid("Unknown Chat Completions codec operation")),
    };
    Ok(result)
}

fn think(input: &Value) -> Result<Value, WireError> {
    let mut state: super::think::Splitter = input
        .get("state")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(input_error)?
        .unwrap_or_default();
    let text = input.get("text").and_then(Value::as_str).unwrap_or_default();
    let flush = input.get("flush").and_then(Value::as_bool).unwrap_or_default();
    let segments = state.read(text, flush);
    Ok(json!({"state": state, "segments": segments}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BindingOptions {
    #[serde(flatten)]
    options: StreamOptions,
    output_format: Option<crate::model::OutputFormat>,
}

pub struct BindingTranslator {
    sse: Option<crate::http::SseDecoder>,
    inner: Result<Translator, WireError>,
}

impl BindingTranslator {
    pub fn new(display_name: String, options: &str) -> Self {
        let inner = parse::<BindingOptions>(options).map(|input| {
            let mut options = input.options;
            if let Some(format) = input.output_format {
                options.json_output = Some(format.kind == "json_schema");
            }
            Translator::new(display_name, options)
        });
        Self { inner, sse: None }
    }

    pub fn push(&mut self, data: String) -> String {
        self.push_data(std::iter::once(data))
    }

    pub fn push_bytes(&mut self, bytes: &[u8], settings: &str) -> Result<Vec<u8>, String> {
        let done = settings.starts_with('!');
        let limits = settings.strip_prefix('!').unwrap_or(settings);
        let mut sse = match self.sse.take() {
            Some(decoder) => decoder,
            None => crate::http::SseDecoder::from_json(limits).map_err(|error| error.to_string())?,
        };
        let result = sse.translate((!done).then_some(bytes), |events| {
            self.push_data(events.into_iter().map(|event| event.data))
        });
        self.sse = Some(sse);
        result.map_err(|error| error.message.into_string())
    }

    pub fn push_packet(&mut self, packet: &[u8]) -> String {
        match crate::http::packet_data(packet) {
            Some(frames) => self.push_data(frames),
            None => encode(Err(invalid("Invalid provider SSE packet"))),
        }
    }

    fn push_data(&mut self, data: impl IntoIterator<Item = impl AsRef<str>>) -> String {
        match self.translator() {
            Ok(translator) => translator.encoded(data),
            Err(error) => encode(Err(error)),
        }
    }

    pub fn finish(&mut self) -> String {
        encode(self.translator().and_then(Translator::finish).map(|completion| {
            let mut value = Map::from_iter([("chunks".into(), Value::Array(completion.chunks))]);
            if completion.nan_input_tokens {
                value.insert("nanInputTokens".into(), Value::Bool(true));
            }
            Value::Object(value)
        }))
    }

    fn translator(&mut self) -> Result<&mut Translator, WireError> {
        self.inner.as_mut().map_err(|error| error.clone())
    }
}

pub(super) fn parse<T: DeserializeOwned>(input: &str) -> Result<T, WireError> {
    parse_wire(input).map_err(input_error)
}

fn input_error(error: serde_json::Error) -> WireError {
    invalid(format!("Invalid Chat Completions codec input: {error}"))
}

fn encode(result: Result<Value, WireError>) -> String {
    let field = match result {
        Ok(value) => ("value".into(), value),
        Err(error) => ("error".into(), json!(error)),
    };
    stringify(&Value::Object(Map::from_iter([field])))
}

#[cfg(test)]
mod tests {
    use super::{serialize_body, serialize_json};
    use serde_json::{Value, json};

    #[test]
    fn compact_text_preserves_empty_content_escaping_and_turn_boundaries() -> serde_json::Result<()> {
        let dialect = super::default_dialect().to_string();
        for kind in ["app", "tool", "user"] {
            let input = json!({"options":{"model":"gpt-6-luna","messages":[
                {"role":"system","content":[{"type":"text","text":"prompt"}]},
                {"role":"assistant","content":[{"type":"text","text":""}]},
                {"role":"user","content":[{"type":"text","text":""}]},
                {"role":"assistant","source":{"kind":"model","replayState":{}},"content":[
                    {"type":"reasoning","text":"thought","providerState":{
                        "protocol":"openai-chat-completions","model":"gpt-6-luna","field":"reasoning"}},
                    {"type":"text","text":"answer"}]},
                {"role":"user","source":{"kind":kind},"content":[{"type":"text","text":"\\\"\n🧪\u{e000}"}]}
            ]}})
            .to_string();
            let portable: Value = serde_json::from_str(&serialize_json(&input, &dialect))?;
            let expected = portable.get("value").map(super::stringify);
            assert_eq!(Some(serialize_body(&input, &dialect)), expected);
        }
        Ok(())
    }

    #[test]
    fn narrowed_ingress_keeps_the_portable_request_body() -> serde_json::Result<()> {
        let request = json!({
            "maxTokens": null,
            "options": {
                "provider": "offline", "model": "gpt-6-luna", "temperature": null,
                "messages": [
                    {"role":"user", "source":{"kind":"user"}, "id":"first", "content":[{"type":"text","text":"🧪"}]},
                    {"role":"assistant", "source":{"kind":"model","replayState":{}}, "content":[
                        {"type":"reasoning","text":"check", "providerState":{
                            "protocol":"openai-chat-completions","model":"gpt-6-luna","field":"reasoning"
                        }},
                        {"type":"tool-call","id":"call","name":"check","arguments":{}}
                    ]},
                    {"role":"user", "source":{"kind":"tool"}, "content":[
                        {"type":"tool-result","toolCallId":"call","content":[{"type":"text","text":"matched"}]}
                    ]}
                ],
                "tools": [{
                    "name":"check","description":null,
                    "parameters":{"type":"object","properties":{"10":{},"2":{}}}
                }]
            }
        })
        .to_string();
        let dialect = super::default_dialect().to_string();
        let portable: Value = serde_json::from_str(&serialize_json(&request, &dialect))?;
        let body = serialize_body(&request, &dialect);
        let candidate: Value = serde_json::from_str(&body)?;
        assert_eq!(portable.get("value"), Some(&candidate));
        assert_eq!(super::stringify(&candidate), body);
        Ok(())
    }
}

#[cfg(test)]
mod profile {
    use super::{parse, project_js_object};
    use serde_json::Value;
    use std::{hint::black_box, time::Instant};

    #[test]
    #[ignore = "requires the offline fixture emitted by p2-wire-ab.mts"]
    fn request_stress_phases() -> Result<(), Box<dyn std::error::Error>> {
        let target = std::env::var("CARGO_TARGET_DIR")?;
        let request = std::fs::read_to_string(std::path::Path::new(&target).join("perf/chat-profile-request.json"))?;
        let dialect = std::fs::read_to_string(std::path::Path::new(&target).join("perf/chat-profile-dialect.json"))?;
        let expected = project_js_object(&request, &dialect);
        serde_json::from_str::<&serde_json::value::RawValue>(&expected)?;
        let mut samples: [Vec<f64>; 4] = std::array::from_fn(|_| Vec::with_capacity(100));
        for sample in 0..115 {
            let start = Instant::now();
            let input = black_box(parse::<super::super::input::Input>(&request)?).project()?;
            let dialect = parse::<Value>(&dialect)?;
            let parse = start.elapsed();
            let (body, [projection, write]) = super::super::request::timed_body(&input, &dialect, request.len())?;
            let start = Instant::now();
            drop((input, dialect));
            let release = start.elapsed();
            assert_eq!(body, expected);
            if sample < 15 {
                continue;
            }
            let stages = [parse, projection, write, release];
            for (times, duration) in samples.iter_mut().zip(stages) {
                times.push(duration.as_secs_f64() * 1000.0);
            }
        }
        for (name, mut times) in ["parse", "projection", "write", "release"].into_iter().zip(samples) {
            times.sort_by(f64::total_cmp);
            let median = times.get(50).ok_or("missing median sample")?;
            let low = times.get(10).ok_or("missing tenth percentile")?;
            let high = times.get(90).ok_or("missing ninetieth percentile")?;
            println!("{name} {median:.3} ms [{low:.3}, {high:.3}]");
        }
        Ok(())
    }
}

#[cfg(test)]
mod slot_tests {
    use super::{default_dialect, project_js_object, serialize_js_body};
    use serde_json::{Value, json};

    #[test]
    fn slots_preserve_tool_expansion_order_and_replay() -> serde_json::Result<()> {
        let dialect = default_dialect().to_string();
        for source in ["user", "app", "tool"] {
            let assistant = json!({"role":"assistant","source":{"kind":"model","replayState":null},
                "content":[{"type":"reasoning","text":"why","providerState":{
                    "protocol":"openai-chat-completions","model":"gpt-6-luna","field":"reasoning"}},
                {"type":"tool-call","id":"a","name":"lookup","arguments":"{}"}]});
            let result = json!({"role":"user","source":{"kind":"tool"},"content":[
                {"type":"tool-result","toolCallId":"a","content":[{"type":"text","text":"found"}]}]});
            let text = "🧪\u{0000}\u{E000}quote\"";
            let full = json!({"options":{"model":"gpt-6-luna","system":"test","messages":[
                {"role":"assistant","content":[{"type":"text","text":text}]}, assistant, result,
                {"role":"user","source":{"kind":source},"content":[{"type":"text","text":text}]}
            ]}})
            .to_string();
            let compact = json!({"options":{"model":"gpt-6-luna","system":"test","messages":[assistant,result]},
                "textSlots":[[0,"assistant",null],[3,"user",source]]})
            .to_string();
            let mut object: Value = serde_json::from_str(&project_js_object(&compact, &dialect))?;
            let mut count = 0;
            for value in object
                .get_mut("messages")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
                .filter_map(|message| message.get_mut("content"))
                .filter(|value| value.is_number())
            {
                assert_eq!(value.as_u64(), Some(count));
                *value = json!(text);
                count += 1;
            }
            assert_eq!(count, 2);
            assert_eq!(super::stringify(&object), serialize_js_body(&full, &dialect));
        }
        Ok(())
    }
}
