//! Render the compaction span alongside the maintenance events it owns.
use super::{Frame, Kind, Span, Spans, Status, WireFault};
use crate::run_engine::protocol::{
    Maintenance,
    maintenance::{Backoff, Status as CompactionStatus, Trigger},
};
use serde_json::{Map, Value, json};

impl Spans {
    pub(in crate::run_engine::session_stream) fn maintenance<'a>(
        &mut self,
        events: &'a [Maintenance],
        at: &'a str,
        output: &mut Vec<Frame<'a>>,
    ) -> Result<(), WireFault> {
        for event in events {
            match event {
                Maintenance::CompactionStart {
                    compaction_id,
                    trigger,
                    estimated_input_tokens,
                } => {
                    self.start_compaction((event, at), (compaction_id, trigger, *estimated_input_tokens), output)?;
                }
                Maintenance::CompactionEnd {
                    compaction_id,
                    status,
                    shadowed_seqs,
                    estimated_tokens_before,
                    estimated_tokens_after,
                    threshold_tokens,
                    estimated_non_compactable_tokens,
                    backoff_reason,
                    usage,
                    error,
                    ..
                } => {
                    let trace = self
                        .compactions
                        .remove(compaction_id)
                        .unwrap_or_else(|| self.root().clone());
                    let result = compaction_output(
                        (shadowed_seqs, *estimated_tokens_before, *estimated_tokens_after),
                        (
                            *threshold_tokens,
                            *estimated_non_compactable_tokens,
                            backoff_reason.as_ref(),
                        ),
                    );
                    output.push(Frame::Maintenance {
                        event,
                        trace: trace.clone(),
                    });
                    output.push(Frame::Span(Span::SpanEnd {
                        trace,
                        at,
                        status: match status {
                            CompactionStatus::Completed => Status::Success,
                            CompactionStatus::Failed => Status::Error,
                        },
                        output: Some(super::Output::Other(result)),
                        usage: usage.as_deref(),
                        error: error
                            .as_ref()
                            .map(|message| json!({"type": "CompactionError", "message": message})),
                    }));
                }
            }
        }
        Ok(())
    }

    fn start_compaction<'a>(
        &mut self,
        (event, at): (&'a Maintenance, &'a str),
        (compaction_id, trigger, estimated_input_tokens): (&str, &Trigger, f64),
        output: &mut Vec<Frame<'a>>,
    ) -> Result<(), WireFault> {
        let trace = self.trace.child(Kind::Compact).map_err(WireFault::Run)?;
        self.compactions.insert(compaction_id.to_owned(), trace.clone());
        let trigger_name = match trigger {
            Trigger::Pressure => "pressure",
            Trigger::ContextOverflow => "context-overflow",
            Trigger::Manual => "manual",
        };
        output.push(Frame::Span(Span::SpanStart {
            trace: trace.clone(),
            at,
            name: format!("compact {trigger_name}"),
            kind: Kind::Compact,
            input: None,
            attributes: super::Attributes::Maintenance(Map::from_iter([
                ("gen_ai.operation.name".into(), json!("compact")),
                ("gen_ai.compaction.id".into(), json!(compaction_id)),
                ("gen_ai.compaction.trigger".into(), json!(trigger)),
                ("gen_ai.input.tokens.estimated".into(), json!(estimated_input_tokens)),
            ])),
        }));
        output.push(Frame::Maintenance { event, trace });
        Ok(())
    }
}

fn compaction_output(
    (shadowed, before, after): (&[u64], f64, f64),
    (threshold, non_compactable, backoff): (Option<f64>, Option<f64>, Option<&Backoff>),
) -> Value {
    let mut result = Map::from_iter([
        ("shadowedSeqs".into(), json!(shadowed)),
        ("estimatedTokensBefore".into(), json!(before)),
        ("estimatedTokensAfter".into(), json!(after)),
    ]);
    let optional = [
        ("thresholdTokens", threshold.map(|tokens| json!(tokens))),
        (
            "estimatedNonCompactableTokens",
            non_compactable.map(|tokens| json!(tokens)),
        ),
        ("backoffReason", backoff.map(|reason| json!(reason))),
    ];
    result.extend(
        optional
            .into_iter()
            .filter_map(|(field, value)| value.map(|value| (field.into(), value))),
    );
    result.into()
}
