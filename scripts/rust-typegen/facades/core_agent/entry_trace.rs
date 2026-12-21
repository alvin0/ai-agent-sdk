use super::super::Module;

pub(super) fn trace_index(module: &mut Module) {
    ts_link!(module, mixed_export [
        [buildTraceTree], [type AgentProcessSpan], [type AgentSpanKind], [type AgentSpanStatus], [type TraceEvent],
       [type TraceRef], [type TraceSpanEnd], [type TraceSpanStart]
    ] from "./trace.ts");
}
