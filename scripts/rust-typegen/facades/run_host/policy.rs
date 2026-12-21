//! Project the serde-tagged continuation families directly from the portable
//! Rust declarations. Only flat named fields and unit variants are accepted.
//! Unknown syntax and unknown wire types are generation errors.
use super::{Module, quote};
use std::collections::BTreeSet;
const POLICY: &str = include_str!("../../../../rust/core/src/run_engine/tool_policy.rs");
const AROUND: &str = include_str!("../../../../rust/core/src/run_engine/tool_around_wave.rs");
const AUTH: &str = include_str!("../../../../rust/core/src/run_engine/authorization.rs");

fn tag(name: &str) -> String {
    assert!(
        name.starts_with(|c: char| c.is_ascii_uppercase()) && name.bytes().all(|b| b.is_ascii_alphanumeric()),
        "invalid wire tag {name}"
    );
    quote(&format!("{}{}", name[..1].to_lowercase(), &name[1..]))
}
fn cases<'a>(src: &'a str, ty: &str) -> Vec<(&'a str, Option<&'a str>)> {
    let (before, tail) = src
        .split_once(&format!("enum {ty} {{"))
        .unwrap_or_else(|| panic!("missing {ty}"));
    let attrs = before.rsplit_once("#[derive").unwrap().1;
    let simple = attrs.contains("rename_all = \"kebab-case\"");
    assert!(
        simple || attrs.contains("rename_all = \"camelCase\""),
        "missing casing contract for {ty}"
    );
    let mut text = tail.split_once("\n}").unwrap().0.trim();
    let mut result = Vec::new();
    while !text.is_empty() {
        let pos = text.find([',', '{']).unwrap();
        let name = text[..pos].trim();
        if simple {
            assert!(!name[1..].contains(|c: char| c.is_ascii_uppercase()));
        }
        text = &text[pos..];
        let fields = if let Some(body) = text.strip_prefix('{') {
            let (inside, rest) = body.split_once('}').unwrap();
            text = rest;
            Some(inside)
        } else {
            None
        };
        text = text.strip_prefix(',').unwrap().trim_start();
        result.push((name, fields));
    }
    assert!(!result.is_empty());
    result
}
fn labels(name: &str) -> String {
    cases(AUTH, name)
        .into_iter()
        .map(|(variant, body)| {
            assert!(body.is_none());
            tag(variant)
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn field(key: &str, ty: &str) -> String {
    assert!(!key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric()));
    let (suffix, host) = match ty {
        "u32" | "SlotId" | "HostValueId" | "InvocationId" | "ContinuationId" | "PolicyId" => ("", "number"),
        "String" => ("", "string"),
        "bool" => ("", "boolean"),
        "Epoch" | "Verdict" | "Value" | "Permission" | "Source" | "BrokerAnswer" => ("", ty),
        "Box<ToolResult>" => ("", "ToolExecutionResult"),
        "Box<ToolOutcome>" => ("", "ToolReply"),
        "Box<ApprovalRequest>" => ("", "ApprovalRequest"),
        "BodyOutcome" => ("", "BodyValue"),
        "Before" => ("", "PreToolDecision"),
        "dispatch::Reply" => ("", "Accepted"),
        "dispatch::Wave" => ("", "Wave"),
        "Vec<PolicyId>" => ("", "number[]"),
        "Option<Source>" => ("?", "Source | null"),
        "Option<String>" => ("?", "string | null"),
        "Option<FailedPipeline>" => ("?", "Failure"),
        "Option<HostValueId>" if key == "updated" => ("?", "number"),
        "Option<HostValueId>" => ("", "number | null"),
        // Host-originated failures always include diagnostics, even though the
        // shared Rust decoder also supports other senders without them.
        "Option<super::FailureDiagnostic>" => ("", "FailureDiagnostic"),
        _ => panic!("unsupported continuation field {key}: {ty}"),
    };
    format!("{key}{suffix}: {host}")
}

fn tagged(m: &mut Module, src: &str, ty: &str, output: &str, internal: &[&str]) {
    let mut omitted = BTreeSet::new();
    m.line(&format!("export type {output} ="));
    for (name, fields) in cases(src, ty) {
        if internal.contains(&name) {
            omitted.insert(name);
            continue;
        }
        let mut values = vec![format!("kind: {}", tag(name))];
        for pair in fields
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let (key, value) = pair.split_once(':').unwrap();
            values.push(field(key.trim(), value.trim()));
        }
        m.line(&format!("  | {{ {} }}", values.join("; ")));
    }
    assert_eq!(internal.len(), omitted.len(), "unrecognized internal transitions");
}
pub(super) fn emit(m: &mut Module) {
    m.import("import type", &["Accepted", "Wave"], "./run-lifecycle-wave.ts");
    m.import("import type", &["ApprovalRequest"], "../../agent/tool/approval.ts");
    m.import(
        "import type",
        &["PreToolDecision", "ToolInterceptor"],
        "../../agent/tool/pipeline-contract.ts",
    );
    m.import(
        "import type",
        &["ToolExecutionResult"],
        "../../agent/tool/definition.ts",
    );
    m.import("import type", &["ToolReply"], "./run-engine-tools.ts");
    m.import("import type", &["FailureDiagnostic"], "./run-protocol.ts");
    m.line("export type Epoch = number & { readonly epoch: unique symbol }");
    m.line("export type Failure = { error: number; diagnostic: FailureDiagnostic }");
    m.line("type Permission = Omit<Awaited<ReturnType<NonNullable<ToolInterceptor['permission']>>>, 'updatedArgs'> & { updatedArgs?: number }");
    m.line(&format!("type Source = {}", labels("Source")));
    // The Rust decoder classifies unrecognized broker strings.
    m.line("type BrokerAnswer = string");
    tagged(m, POLICY, "Verdict", "Verdict", &[]);
    tagged(m, POLICY, "Receipt", "PolicyReceipt", &[]);
    tagged(
        m,
        POLICY,
        "Effect",
        "PolicyEffect",
        &[
            "Dispatch",
            "Declined",
            "LifecycleStopped",
            "Withdrawn",
            "InvalidArguments",
            "Failure",
        ],
    );
    tagged(m, AROUND, "Value", "Value", &[]);
    tagged(m, AROUND, "Action", "AroundEffect", &[]);
    tagged(m, AROUND, "BodyOutcome", "BodyValue", &[]);
    tagged(m, AROUND, "Receipt", "AroundReply", &[]);
    m.line("export type AroundReceipt = { slot: number; receipt: AroundReply }");
}
