//! Normalize a captured AgentCompactionConfig and provider metadata into the
//! same checked selection request used by callers supplying explicit limits.
use super::{CompactionTrigger, Limits, ModelLimits, Request, Stamp, ToolDefinition, WireFault, decode, selection};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Header {
    id: String,
    trigger: CompactionTrigger,
    provider: String,
    model: String,
    stamp: Stamp,
    system: Option<String>,
    tools: Vec<ToolDefinition>,
}

// The SDK's immutable policy also contains host-only routing, timer and
// retry settings. Only selection and generation limits are consumed here.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    max_input_tokens: Option<f64>,
    threshold_ratio: f64,
    retain_tokens: Option<f64>,
    retain_ratio: Option<f64>,
    max_summary_tokens: f64,
    max_summary_input_chars: u64,
    max_summary_request_bytes: Option<u64>,
    max_summary_request_chars: u64,
    max_tool_result_chars: u64,
    max_summary_response_bytes: u64,
    max_summary_stream_events: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Metadata {
    budget: Option<Budget>,
    output: Option<f64>,
    context_window: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Budget {
    context_window: f64,
    output_reserve: f64,
}

pub(super) fn admit(encoded: &str) -> Result<Request, WireFault> {
    // Object = explicit Cargo request. Tuple = header, policy, model facts.
    // Decode only once, including large schema arrays.
    if !encoded.trim_start().starts_with('[') {
        return decode(encoded);
    }
    let (header, policy, metadata): (Header, Policy, Metadata) = decode(encoded)?;
    let mut summary_limits = ModelLimits::default();
    summary_limits.max_model_response_bytes = Some(policy.max_summary_response_bytes);
    summary_limits.max_model_stream_events = Some(policy.max_summary_stream_events);
    Ok(Request {
        id: header.id,
        trigger: header.trigger,
        provider: header.provider,
        model: header.model,
        stamp: header.stamp,
        system: header.system,
        tools: header.tools,
        pins: Vec::new(),
        generation: Some(selection::SummaryLimits::new(
            policy.max_summary_tokens,
            metadata.output,
            metadata.context_window,
        )),
        summary_limits,
        limits: Limits {
            context: metadata.budget.map(|b| [b.context_window, b.output_reserve]),
            max_input_tokens: policy.max_input_tokens,
            threshold_ratio: policy.threshold_ratio,
            retain_tokens: policy.retain_tokens,
            retain_ratio: policy.retain_ratio.unwrap_or(crate::compaction_config::RETAIN_RATIO),
        },
        max_summary_input_chars: policy.max_summary_input_chars,
        max_summary_request_bytes: policy.max_summary_request_bytes,
        max_summary_request_chars: policy.max_summary_request_chars,
        max_tool_result_chars: policy.max_tool_result_chars,
    })
}

#[cfg(test)]
mod tests {
    use super::admit;
    use serde_json::json;

    #[test]
    fn captured_limits_reserve_context_and_default_retention() -> Result<(), Box<dyn std::error::Error>> {
        let mut packet = json!([
            {"id":"summary","trigger":"manual","provider":"offline","model":"gpt-6-luna",
             "stamp":{"at":"2026-01-01T00:00:00Z","monotonicMs":2},"tools":[]},
            {"retainRatio":null,"maxSummaryTokens":256,"thresholdRatio":0.8,"maxSummaryInputChars":4096,
             "maxSummaryRequestChars":32000,"maxToolResultChars":800,
             "maxSummaryResponseBytes":1024,"maxSummaryStreamEvents":12},
            {"budget":{"contextWindow":4096,"outputReserve":512},"contextWindow":101,"output":200}
        ]);
        let request = admit(&packet.to_string())?;
        assert_eq!(request.limits.context, Some([4096.0, 512.0]));
        assert_eq!(request.limits.retain_ratio, 0.2);
        assert_eq!(request.generation.map(|g| g.maximum()), Some(100.0));
        assert_eq!(request.summary_limits.max_model_response_bytes, Some(1024));
        assert_eq!(request.summary_limits.max_model_stream_events, Some(12));
        *packet.pointer_mut("/1/retainRatio").ok_or("missing ratio")? = json!(0.4);
        *packet.pointer_mut("/2/budget").ok_or("missing budget")? = json!(null);
        let request = admit(&packet.to_string())?;
        assert_eq!(request.limits.context, None);
        assert_eq!(request.limits.retain_ratio, 0.4);
        *packet
            .pointer_mut("/1/maxSummaryResponseBytes")
            .ok_or("missing limit")? = json!(-1);
        assert!(admit(&packet.to_string()).is_err());
        Ok(())
    }
}
