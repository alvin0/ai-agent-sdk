//! A terminal tag has one payload and one public error construction rule.
//! Emitting both together prevents the projection from losing causes/codes.
use super::{Module, quote};

enum Failure {
    Fixed(&'static str, &'static str),
    Wrapped(&'static str, Option<&'static str>),
    Capacity,
    Sdk,
    Retained,
}
use Failure::*;
const FAILURES: &[(&str, Failure)] = &[
    ("memory", Sdk),
    (
        "runtime-aborted",
        Fixed("RUNTIME_OPERATION_ABORTED", "Runtime operation was aborted"),
    ),
    (
        "usage-required",
        Fixed(
            "USAGE_REQUIRED",
            "provider usage is required by the configured run policy",
        ),
    ),
    (
        "audit-unavailable",
        Fixed(
            "OBSERVABILITY_AUDIT_UNAVAILABLE",
            "audit observation checkpoint failed after run finalization",
        ),
    ),
    ("history-limit", Capacity),
    (
        "event-buffer-overflow",
        Fixed(
            "LEDGER_LIMIT_EXCEEDED",
            "public run event buffer exceeded its resource limit",
        ),
    ),
    ("lifecycle-stopped", Wrapped("LifecycleHookStop", None)),
    ("program-tool-choice", Wrapped("TypeError", None)),
    (
        "invalid-continuation",
        Wrapped(
            "TypeError",
            Some("Turn continuation requires app-sourced user messages"),
        ),
    ),
    ("host-failure", Retained),
];

impl Failure {
    fn payload(&self) -> &'static str {
        match self {
            Sdk => "; code: string; message: string",
            Capacity | Wrapped(_, None) => "; message: string",
            Retained => "; error: number",
            Fixed(..) | Wrapped(_, Some(_)) => "",
        }
    }

    fn construct(&self) -> String {
        let cause=match self {
            Fixed(code,text)=>return format!("new AgentRunError({}, {}, response.report)",quote(text),quote(code)),
            Capacity=>return "new AgentRunError(reason.message, 'AGENT_RUN_FAILED', response.report, { cause: new RangeError(reason.message) })".into(),
            Wrapped(class,text)=>format!("new {class}({})",text.map_or_else(||"reason.message".to_string(),quote)),
            Sdk=>"new AgentSdkError(reason.message, reason.code)".into(),
            Retained=>"errors[reason.error]".into(),
        };
        format!("reportedFailure({cause}, response.report)")
    }
}
pub(super) fn emit(m: &mut Module) {
    for (symbol, path) in [
        ("LifecycleHookStop", "./agent-hook-stop.ts"),
        ("AgentSdkError", "../../errors/agent-sdk-error.ts"),
        ("AgentRunError", "../../agent/accounting/error.ts"),
    ] {
        m.import("import", &[symbol], path);
    }
    m.import("import type", &["AgentResponse"], "../../agent/session-contract.ts");
    m.import("import type", &["Publication"], "./run-host-executor.ts");
    m.import("import", &["errorCodeOf", "messageOf"], "../../errors/thrown-value.ts");
    m.line("export type RunFailure =");
    for (tag, error) in FAILURES {
        m.line(&format!("  | {{ kind: {}{} }}", quote(tag), error.payload()));
    }
    m.line("export function reportedFailure(cause: unknown, report: AgentResponse['report']): AgentRunError {");
    m.line("  return new AgentRunError(messageOf(cause), errorCodeOf(cause) ?? 'AGENT_RUN_FAILED', report, { cause })");
    m.line("}");
    m.line("export function checkRunPublication(result: Publication, response: AgentResponse, errors: readonly unknown[]): void {");
    m.line("  const reason = result.failure");
    m.line("  switch (reason?.kind) {");
    for (tag, error) in FAILURES {
        m.line(&format!("    case {}: throw {}", quote(tag), error.construct()));
    }
    m.line("  }");
    m.line("}");
}
