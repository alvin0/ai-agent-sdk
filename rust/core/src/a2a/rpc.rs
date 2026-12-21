use serde_json::{Value, json};

pub fn request(method: &str, params: &Value, id: &Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params, "id": id})
}

pub fn decode(raw: &str, id: &Value, method: &str, streaming: bool) -> Value {
    if streaming && raw.trim_matches(crate::code_mode::js_space).is_empty() {
        return json!({"message": "Attempted to process empty SSE event data."});
    }
    match serde_json::from_str(&crate::js_json_utf16::encode(raw)) {
        Ok(value) => response(&value, id, method, streaming.then_some(raw)),
        Err(_) => json!({"syntax": true}),
    }
}

pub fn response(value: &Value, id: &Value, method: &str, event: Option<&str>) -> Value {
    let remote_error = value.get("error");
    let actual = value.get("id");
    if (event.is_some() || remote_error.is_none()) && actual.is_none_or(|actual| !same_id(actual, id)) {
        let actual = actual.map_or_else(|| "undefined".into(), js_text);
        let source = if event.is_some() {
            "in SSE event".into()
        } else {
            format!("for method {method}")
        };
        return json!({"message": format!("JSON-RPC response ID mismatch {source}. Expected {id}, got {actual}.")});
    }
    if let Some(error) = remote_error {
        return match event {
            None => json!({"rpcError": value}),
            Some(_) => {
                let message = error.get("message").map_or_else(|| "undefined".into(), js_text);
                let code = error.get("code").map_or_else(|| "undefined".into(), js_text);
                let data = error.get("data").filter(|data| !data.is_null() && *data != false);
                let data = data.map_or_else(|| "{}".into(), Value::to_string);
                json!({
                    "rpcError": value,
                    "message": format!("SSE event contained an error: {message} (Code: {code}) Data: {data}")
                })
            }
        };
    }
    match (value.get("result"), event) {
        (None, Some(event)) => {
            json!({"message": format!("SSE event JSON-RPC response is missing 'result' field. Data: {event}")})
        }
        (result, _) => json!({"result": result}),
    }
}

fn same_id(actual: &Value, expected: &Value) -> bool {
    match (actual.as_f64(), expected.as_f64()) {
        (Some(actual), Some(expected)) => actual == expected,
        _ => actual == expected,
    }
}

fn js_text(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

#[derive(Default)]
pub struct Sse {
    buffer: String,
    data: String,
    data_chars: usize,
}

const MAX_EVENT_CHARS: usize = 4 * 1024 * 1024;

impl Sse {
    pub fn push(&mut self, chunk: &str, eof: bool) -> Value {
        let (events, error) = self.push_batch(chunk, eof);
        json!({"events": events, "error": error})
    }

    pub(crate) fn push_batch(&mut self, chunk: &str, eof: bool) -> (Vec<String>, Option<String>) {
        let mut buffer = std::mem::take(&mut self.buffer);
        buffer.push_str(chunk);
        let mut events = Vec::new();
        let mut consumed = 0;
        let mut error = None;
        for line in buffer.split_inclusive('\n') {
            let Some(line) = line.strip_suffix('\n') else { break };
            consumed += line.len() + 1;
            if line.encode_utf16().count() > MAX_EVENT_CHARS {
                error = Some(size_error("SSE line"));
                break;
            }
            let line = line.strip_suffix('\r').unwrap_or(line);
            if line.is_empty() && !self.data.is_empty() {
                self.data_chars = 0;
                events.push(std::mem::take(&mut self.data));
            } else if line.strip_prefix("data:").is_some_and(|data| self.push_data(data)) {
                error = Some(size_error("SSE event data"));
                break;
            }
        }
        buffer.drain(..consumed);
        self.buffer = buffer;
        if error.is_none() && self.buffer.encode_utf16().count() > MAX_EVENT_CHARS {
            error = Some(size_error("SSE line"));
        }
        if error.is_none() && eof && !self.data.is_empty() {
            self.data_chars = 0;
            events.push(std::mem::take(&mut self.data));
        }
        (events, error)
    }

    fn push_data(&mut self, data: &str) -> bool {
        if !self.data.is_empty() {
            self.data.push('\n');
            self.data_chars += 1;
        }
        let data = data.strip_prefix(' ').unwrap_or(data);
        self.data.push_str(data);
        self.data_chars += data.encode_utf16().count();
        self.data_chars > MAX_EVENT_CHARS
    }
}

fn size_error(what: &str) -> String {
    format!(
        "{what} exceeded the maximum allowed size of {MAX_EVENT_CHARS} bytes. \
         Pass maxEventSizeBytes to raise the limit, or prefer FileWithUri parts for large payloads."
    )
}
