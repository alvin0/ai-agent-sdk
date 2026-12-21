use super::OUTPUT_NAME;
use crate::decision::{
    AbortSignal, Host, Outcome, TextMode, fault, get, host_failure,
    input::{fields, object},
    malformed, put, result, string,
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub(in crate::decision) async fn run(
    host: &impl Host,
    plan: &Value,
    parent: &AbortSignal,
    (mode, batched): (TextMode, bool),
) -> Outcome {
    super::super::execution::deadline(
        host,
        parent,
        (get(plan, "timeoutMs").as_u64(), "LLM decision deadline exceeded"),
        |signal| async move {
            if batched {
                let reply = host.call("consume", Value::Null, &signal).await.map_err(host_failure)?;
                return serde_json::from_value(reply).map_err(|_| malformed("Invalid LLM decision stream result"))?;
            }
            let mut stream = Stream::new(plan.clone(), mode);
            loop {
                let chunk = host.call("next", Value::Null, &signal).await.map_err(host_failure)?;
                if !stream.push(&chunk)? {
                    return stream.finish();
                }
            }
        },
    )
    .await
}

#[derive(Default)]
struct Output {
    mode: TextMode,
    finished: bool,
    chunks: usize,
    indices: HashSet<String>,
    text: String,
    text_count: usize,
    tools: Vec<String>,
    delta_bytes: u64,
    block_bytes: u64,
    usage: Option<Value>,
}

impl Output {
    fn count(bytes: &mut u64, text: &Value, max: u64, mode: TextMode) -> Result<(), Value> {
        *bytes += mode.lengths(string(text)).1 as u64;
        if *bytes > max {
            return Err(malformed("LLM decision response exceeds byte limit"));
        }
        Ok(())
    }

    fn accept(&mut self, chunk: &Value, max: u64, tool: bool) -> Result<(), Value> {
        self.chunks += 1;
        if self.finished || self.chunks > 100_000 {
            return Err(malformed("Invalid LLM decision stream sequence"));
        }
        match string(get(chunk, "type")) {
            "text-delta" | "reasoning-delta" => Self::count(&mut self.delta_bytes, get(chunk, "text"), max, self.mode)?,
            "tool-call-delta" => Self::count(&mut self.delta_bytes, get(chunk, "argumentsDelta"), max, self.mode)?,
            "image-delta" => return Err(malformed("Unexpected LLM decision content")),
            "block-start" if !matches!(string(get(chunk, "blockType")), "text" | "reasoning" | "tool-call") => {
                return Err(malformed("Unexpected LLM decision content"));
            }
            "block-end" => self.block(chunk, max)?,
            "usage" => {
                if self.usage.is_some() {
                    return Err(malformed("Duplicate LLM decision usage"));
                }
                super::super::input::validate_json(get(chunk, "usage"), 2_097_152, self.mode)
                    .map_err(|_| malformed("Invalid LLM decision usage"))?;
                self.usage = Some(get(chunk, "usage").clone());
            }
            "finish" => self.finish(get(chunk, "reason"), tool)?,
            _ => {}
        }
        Ok(())
    }

    fn block(&mut self, chunk: &Value, max: u64) -> Result<(), Value> {
        if !self.indices.insert(self.mode.stringify(get(chunk, "index"))) {
            return Err(malformed("Duplicate LLM decision block"));
        }
        let block = get(chunk, "block");
        match string(get(block, "type")) {
            "text" => {
                Self::count(&mut self.block_bytes, get(block, "text"), max, self.mode)?;
                self.text.push_str(string(get(block, "text")));
                self.text_count += 1;
            }
            "reasoning" => Self::count(&mut self.block_bytes, get(block, "text"), max, self.mode)?,
            "tool-call" => {
                Self::count(&mut self.block_bytes, get(block, "arguments"), max, self.mode)?;
                if get(block, "name") != OUTPUT_NAME {
                    return Err(malformed("Unexpected LLM decision tool"));
                }
                self.tools.push(string(get(block, "arguments")).into());
            }
            _ => return Err(malformed("Unexpected LLM decision content")),
        }
        Ok(())
    }

    fn finish(&mut self, reason: &Value, tool: bool) -> Result<(), Value> {
        let kind = string(get(reason, "kind"));
        if matches!(kind, "error" | "aborted") {
            let failure = get(reason, "failure");
            let mut error = fault(string(get(failure, "code")), "LLM decision generation failed");
            put(&mut error, "failure", failure.clone());
            return Err(error);
        }
        if kind != if tool { "tool-calls" } else { "stop" } {
            return Err(malformed("LLM decision generation did not complete successfully"));
        }
        self.finished = true;
        Ok(())
    }
}

struct Stream {
    plan: Value,
    output: Output,
    tool: bool,
    max: u64,
}

impl Stream {
    fn new(plan: Value, mode: TextMode) -> Self {
        let config = get(&plan, "config");
        let tool = get(config, "mode") == "tool";
        let max = get(config, "maxBytes").as_u64().unwrap_or(2_097_152);
        Self {
            plan,
            tool,
            max,
            output: Output {
                mode,
                ..Output::default()
            },
        }
    }

    fn push(&mut self, chunk: &Value) -> Result<bool, Value> {
        if chunk.is_null() {
            return Ok(false);
        }
        self.output.accept(chunk, self.max, self.tool)?;
        Ok(true)
    }

    fn finish(self) -> Outcome {
        let evidence = get(get(&self.plan, "config"), "evidence") == true;
        decode(self.output, &self.plan, self.tool, evidence)
    }
}

#[cfg(feature = "js-glue")]
pub(crate) struct JsStream(Stream);

#[cfg(feature = "js-glue")]
impl JsStream {
    pub(crate) fn new(plan: &str) -> serde_json::Result<Self> {
        let mode = TextMode::Utf16;
        mode.parse(plan).map(|plan| Self(Stream::new(plan, mode)))
    }

    pub(crate) fn push(&mut self, chunk: &str) -> serde_json::Result<Result<bool, Value>> {
        self.0.output.mode.parse(chunk).map(|chunk| self.0.push(&chunk))
    }

    pub(crate) fn finish(self) -> Outcome {
        self.0.finish()
    }
}

fn exact(map: &Map<String, Value>, expected: impl IntoIterator<Item = impl AsRef<str>>) -> Result<(), Value> {
    let expected: Vec<_> = expected.into_iter().collect();
    if map.len() != expected.len() || expected.iter().any(|key| !map.contains_key(key.as_ref())) {
        return Err(malformed("LLM decision fields do not match the requested schema"));
    }
    Ok(())
}

fn decode(output: Output, plan: &Value, tool: bool, evidence: bool) -> Outcome {
    if !output.finished {
        return Err(fault("STREAM_CLOSED", "LLM decision stream ended without finish"));
    }
    if if tool {
        output.tools.len() != 1
    } else {
        !output.tools.is_empty() || output.text_count == 0
    } {
        return Err(malformed("Missing or ambiguous LLM decision output"));
    }
    let text = if tool {
        output.tools.first().map_or("", String::as_str)
    } else {
        &output.text
    };
    let value: Value = output
        .mode
        .parse(&output.mode.restore(text.to_owned(), true))
        .map_err(|_| malformed("LLM decision returned invalid JSON"))?;
    exact(object(&value, "LLM decision output", true)?, ["answers"])?;
    let answers_value = get(&value, "answers");
    let answers = object(answers_value, "LLM decision answers", true)?;
    let questions = get(plan, "questions");
    let requested = object(questions, "questions", false)?;
    exact(answers, requested.keys())?;
    let answers: Map<_, _> = fields(requested)
        .into_iter()
        .map(|(id, question)| {
            decode_answer(get(answers_value, id), question, evidence).map(|answer| (id.clone(), answer))
        })
        .collect::<Result<_, _>>()?;
    let mut value = json!({ "model": get(plan, "model"), "answers": answers });
    if let Some(usage) = output.usage {
        put(&mut value, "usage", usage);
    }
    result::validate(&value, questions, false, output.mode)
}

fn decode_answer(raw: &Value, question: &Value, evidence: bool) -> Outcome {
    let answer = object(raw, "LLM decision answer", true)?;
    let kind = string(get(question, "type"));
    let expected: &[&str] = match (kind, evidence) {
        ("choice", false) => &["choice"],
        ("choice", true) => &["choice", "probabilities", "confidence"],
        ("score", false) => &["score"],
        ("score", true) => &["probabilities", "confidence"],
        ("boolean", true) => &["value", "probabilityTrue"],
        _ => &["value"],
    };
    exact(answer, expected.iter().copied())?;
    if kind == "boolean"
        && evidence
        && *get(raw, "value") != json!(get(raw, "probabilityTrue").as_f64().is_some_and(|p| p >= 0.5))
    {
        return Err(malformed("LLM boolean does not agree with its evidence"));
    }
    let mut answer = raw.clone();
    if kind == "score" && evidence {
        let probabilities = object(get(raw, "probabilities"), "probabilities", true)?;
        let score = fields(probabilities)
            .into_iter()
            .map(|(i, p)| i.parse::<f64>().unwrap_or(f64::NAN) * p.as_f64().unwrap_or(f64::NAN))
            .sum::<f64>();
        put(&mut answer, "score", json!(score));
    }
    put(&mut answer, "type", json!(kind));
    if evidence {
        put(&mut answer, "probabilitySource", json!("model-generated"));
    }
    Ok(answer)
}
