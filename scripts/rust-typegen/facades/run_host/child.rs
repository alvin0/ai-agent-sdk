//! A child effect specifies a method and a typed ordered argument list.
//! That one specification drives method declaration, input discriminant,
//! result type, optional approval wait notification and reply projection.
use super::{Fields, Module, quote};
use std::collections::{BTreeMap, BTreeSet};
enum Shape {
    /// The host only says that it did the work.
    Done,
    Value(&'static str),
    Optional(&'static str),
    Spread,
}
struct Reply(&'static str, Shape, &'static str);
const EXECUTED: Reply = Reply("executed", Shape::Value("outcome"), "ToolOutcome");
enum Wait {
    Sync,
    Possible,
    Approval,
}
struct Operation(&'static str, Fields, Wait, &'static Reply);
const OPERATIONS: &[Operation] = &[
    Operation(
        "executePlain",
        &[
            ("tool", "number"),
            ("call", "Omit<ToolCallRequest, 'rawArguments'> & { args: unknown }"),
            ("timeout?", "ToolDeadline"),
        ],
        Wait::Possible,
        &EXECUTED,
    ),
    Operation(
        "prepare",
        &[("tool", "number"), ("call", "ToolCallRequest")],
        Wait::Sync,
        &Reply("prepared", Shape::Value("prepared"), "ToolPreparation"),
    ),
    Operation(
        "authorize",
        &[("actions", "PolicyEffect[]"), ("waits?", "true")],
        Wait::Approval,
        &Reply("authorized", Shape::Value("replies"), "PolicyReceipt[]"),
    ),
    Operation(
        "checkpoint",
        &[("args", "number"), ("call", "ToolCallRequest")],
        Wait::Possible,
        &Reply("checkpointed", Shape::Optional("failure"), "string"),
    ),
    Operation(
        "execute",
        &[
            ("args", "number"),
            ("timeout?", "ToolDeadline"),
            ("around?", "number[]"),
        ],
        Wait::Possible,
        &EXECUTED,
    ),
    Operation(
        "ask",
        &[("request", "UserInputRequest"), ("timeoutMs?", "number")],
        Wait::Sync,
        &Reply("asked", Shape::Done, "void"),
    ),
    Operation(
        "answer",
        &[("waits?", "true")],
        Wait::Approval,
        &Reply("answered", Shape::Value("answer"), "object"),
    ),
    Operation(
        "review",
        &[
            ("args", "number"),
            ("callbacks", "number[]"),
            ("result", "ToolExecutionResult"),
            ("hook?", "Wave"),
        ],
        Wait::Possible,
        &Reply("reviewed", Shape::Spread, "Reviewed"),
    ),
];

impl Reply {
    fn project(&self, value: &str) -> String {
        let detail = match self.1 {
            Shape::Done => return format!("{{ kind: {} }}", quote(self.0)),
            Shape::Value(field) => format!("{field}: {value}"),
            Shape::Optional(field) => format!("...({value} === undefined ? {{}} : {{ {field}: {value} }})"),
            Shape::Spread => format!("...{value}"),
        };
        format!("{{ kind: {}, {detail} }}", quote(self.0))
    }
    fn declaration(&self) -> String {
        let tag = quote(self.0);
        let ty = self.2;
        match self.1 {
            Shape::Done => format!("{{ kind: {tag} }}"),
            Shape::Value(field) => format!("{{ kind: {tag}; {field}: {ty} }}"),
            Shape::Optional(field) => format!("{{ kind: {tag}; {field}?: {ty} }}"),
            Shape::Spread => format!("({{ kind: {tag} }} & {ty})"),
        }
    }
    fn value_type(&self) -> String {
        match self.1 {
            Shape::Optional(_) => format!("{} | undefined", self.2),
            _ => self.2.into(),
        }
    }
}
pub(super) fn emit(m: &mut Module) {
    for (items, path) in [
        (&["ToolOutcome"][..], "./run-program-port.ts"),
        (&["ToolCallRequest"][..], "../../agent/tool/pipeline-contract.ts"),
        (&["UserInputRequest"][..], "../../agent/mode/user-input.ts"),
        (&["ToolDeadline"][..], "./run-tool-deadline.ts"),
        (&["PolicyEffect", "PolicyReceipt"][..], "./run-tool-policy.ts"),
        (&["ToolPreparation"][..], "./run-engine-tools.ts"),
        (&["Reviewed"][..], "./run-tool-after.ts"),
        (&["Wave"][..], "./run-lifecycle-wave.ts"),
        (&["ToolExecutionResult"][..], "../../agent/tool/definition.ts"),
    ] {
        m.import("import type", items, path);
    }
    let mut seen = BTreeSet::new();
    let mut responses = BTreeMap::new();
    m.line("export type ChildEffect =");
    for Operation(name, inputs, _, reply) in OPERATIONS {
        assert!(seen.insert(name));
        let args = inputs
            .iter()
            .map(|(key, ty)| format!("{key}: {ty}"))
            .collect::<Vec<_>>()
            .join("; ");
        m.line(&format!("  | {{ kind: {}; {args} }}", quote(name)));
        if let Some(previous) = responses.insert(reply.0, reply.declaration()) {
            assert_eq!(previous, reply.declaration());
        }
    }
    m.line("type Completion =");
    for row in responses.values() {
        m.line(&format!("  | {row}"));
    }
    m.line("export interface ChildCapabilities {");
    for Operation(name, inputs, wait, reply) in OPERATIONS {
        let args = inputs
            .iter()
            .map(|(key, ty)| {
                let arg = key.trim_end_matches('?');
                let optional = if arg == *key { "" } else { " | undefined" };
                let modifier = if ty.ends_with("[]") { "readonly " } else { "" };
                format!("{arg}: {modifier}{ty}{optional}")
            })
            .collect::<Vec<_>>()
            .join(", ");
        let ty = reply.value_type();
        let extra = if matches!(wait, Wait::Sync) {
            String::new()
        } else {
            format!(" | Promise<{ty}>")
        };
        m.line(&format!("  {name}({args}): {ty}{extra}"));
    }
    m.line("}");
    m.line("export function performChild(effect: ChildEffect, host: ChildCapabilities, observe: (waiting: boolean) => void): Completion | Promise<Completion> {");
    m.line("  switch (effect.kind) {");
    for Operation(name, inputs, wait, reply) in OPERATIONS {
        let args = inputs
            .iter()
            .map(|(key, _)| format!("effect.{}", key.trim_end_matches('?')))
            .collect::<Vec<_>>()
            .join(", ");
        m.line(&format!("    case {}: {{", quote(name)));
        let bound = if matches!(reply.1, Shape::Done) {
            ""
        } else {
            "const value = "
        };
        m.line(&format!("      {bound}host.{name}({args})"));
        if !matches!(wait, Wait::Sync) {
            m.line("      if (value instanceof Promise) {");
            let source = if matches!(wait, Wait::Approval) {
                assert!(inputs.iter().any(|(key, _)| *key == "waits?"));
                m.line("        const tracked = effect.waits !== undefined");
                m.line("        if (tracked) observe(true)");
                m.line("        const result = tracked ? value.finally(() => observe(false)) : value");
                "result"
            } else {
                "value"
            };
            m.line(&format!(
                "        return {source}.then((reply): Completion => ({}))",
                reply.project("reply")
            ));
            m.line("      }");
        }
        m.line(&format!("      return {}", reply.project("value")));
        m.line("    }");
    }
    m.line("  }");
    m.line("}");
}
