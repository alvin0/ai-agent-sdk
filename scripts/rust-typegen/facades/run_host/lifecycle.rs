//! Rust admission tags and their public callback views. Generate both the
//! discriminated union and its exhaustive projection from the same rows.
use super::{Field, Module, Projection, Variant, field};

fn variant(tag: &'static str, fields: Vec<Field>) -> Variant {
    Variant {
        tags: vec![tag],
        fields,
    }
}

fn select(source: &'static str, ty: &'static str, paths: &'static [(&'static str, &'static str)]) -> Field {
    Field {
        source,
        ty,
        projection: Projection::Select(paths),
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
        variant(
            "subagentStart",
            vec![Field {
                source: "worker",
                ty: "Worker",
                projection: Projection::Spread,
            }],
        ),
        variant(
            "subagentStop",
            stop(select(
                "worker",
                "Worker",
                &[("agentId", ".agentId"), ("agentType", ".agentType")],
            )),
        ),
        variant("end", vec![field("reason", "'close' | 'reset' | 'error'")]),
        variant("start", vec![field("source", "'startup' | 'resume'")]),
        variant(
            "instructionsLoaded",
            vec![
                select("id", "string", &[("source", "")]),
                field("loadReason", "'session-start' | 'lazy'"),
            ],
        ),
        Variant {
            tags: vec!["preModelSwitch", "postModelSwitch"],
            fields: vec![
                select(
                    "from",
                    "Route",
                    &[("fromProvider", ".provider"), ("fromModel", ".model")],
                ),
                select("to", "Route", &[("toProvider", ".provider"), ("toModel", ".model")]),
            ],
        },
    ];
    let admissions = [
        variant(
            "notification",
            vec![field("notificationType", "string"), field("message", "string")],
        ),
        variant(
            "stopFailure",
            vec![select(
                "reason",
                "{ failure: unknown }",
                &[("reason", ""), ("error", ".failure")],
            )],
        ),
        variant("stop", stop(field("reason", "unknown"))),
        variant(
            "userPromptSubmit",
            vec![field("prompt", "string"), field("message", "UserMessage")],
        ),
    ];
    module.import("import type", &["HookBaseInput"], "../../agent/hooks/types.ts");
    module.import("import type", &["UserMessage"], "../../message/index.ts");
    module.import("import type", &["Payload", "Wave"], "./run-lifecycle-wave.ts");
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
    module.line(
        "type Identity = Pick<HookBaseInput, 'conversationId' | 'runId' | 'turn' | 'step' | 'agentId' | 'agentType'>",
    );
    module.line("export function admissionPayload({ payload }: LifecycleAdmission, identity: Identity): Payload {");
    for (name, rows) in [("payload", &admissions[..]), ("intent", &intents[..])] {
        if name == "intent" {
            module.line("  const { intent } = payload");
        }
        module.line(&format!("  switch ({name}.kind) {{"));
        for row in rows {
            row.project(module, name);
        }
        module.line("  }");
    }
    module.line("}");
}
