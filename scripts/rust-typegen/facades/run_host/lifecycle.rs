//! Admission types. The Rust wave owner projects live values.
use super::{Field, Module, Variant, field};

fn variant(tag: &'static str, fields: Vec<Field>) -> Variant {
    Variant {
        tags: vec![tag],
        fields,
    }
}

fn stop(subject: Field) -> Vec<Field> {
    vec![
        subject,
        field("lastAssistantMessage", "string"),
        field("stopHookActive", "boolean"),
    ]
}

pub(super) fn emit(module: &mut Module) {
    let intents = [
        variant("subagentStart", vec![field("worker", "Worker")]),
        variant("subagentStop", stop(field("worker", "Worker"))),
        variant("end", vec![field("reason", "'close' | 'reset' | 'error'")]),
        variant("start", vec![field("source", "'startup' | 'resume'")]),
        variant(
            "instructionsLoaded",
            vec![field("id", "string"), field("loadReason", "'session-start' | 'lazy'")],
        ),
        Variant {
            tags: vec!["preModelSwitch", "postModelSwitch"],
            fields: vec![field("from", "Route"), field("to", "Route")],
        },
    ];
    let admissions = [
        variant(
            "notification",
            vec![field("notificationType", "string"), field("message", "string")],
        ),
        variant(
            "stopFailure",
            vec![field("reason", "{ failure: unknown }"), field("uncoded?", "true")],
        ),
        variant("stop", stop(field("reason", "unknown"))),
        variant(
            "userPromptSubmit",
            vec![field("prompt", "string"), field("message", "UserMessage")],
        ),
    ];
    module.import("import type", &["UserMessage"], "../../message/index.ts");
    module.import("import type", &["Wave"], "./run-lifecycle-wave.ts");
    module.line("type Route = { provider: string; model: string }");
    module.line("type Worker = { agentId: string; agentType: string; task?: string }");
    for (ty, rows) in [("Intent", &intents[..]), ("Admission", &admissions[..])] {
        module.line(&format!("type {ty} ="));
        for row in rows {
            module.line(&format!("  | {}", row.shape()));
        }
    }
    module.line("  | { kind: 'lifecycle'; intent: Intent }");
    module.line("export type LifecycleAdmission = { wave: Wave; payload: Admission }");
}
