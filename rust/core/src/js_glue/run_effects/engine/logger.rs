//! Shared correlation for dynamic tool preparation and managed members.
use super::{Js, JsResult};

pub(in crate::js_glue) fn root_correlation<J: Js>(j: J, direct: &J::Value) -> JsResult<J> {
    let [trace, span, run, conversation, session] = j.read_slots(
        direct,
        ["traceId", "parentSpanId", "runId", "conversationId", "conversationId"],
    )?;
    j.record_static(&[
        ("traceId", trace),
        ("spanId", span),
        ("parentSpanId", j.null()),
        ("runId", run),
        ("conversationId", conversation),
        ("sessionId", session),
    ])
}
