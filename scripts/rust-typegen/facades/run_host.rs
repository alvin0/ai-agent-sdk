//! Compile host projections at build time. No descriptor table or dynamic
//! property walker is passed to the JS runtime.
use super::{Module, Registry, quote};
mod receipts;
mod replies;
mod leases;
mod capabilities;
mod catalog;
mod child;
mod commands;
mod entry;
mod failures;
mod lifecycle;
mod lifetimes;
mod model;
mod options;
mod policy;
mod ports;
mod protocol;
mod request;
mod settlement;
mod team;
mod team_wire;
mod capture_tree;
mod history_window;
mod team_scopes;
mod team_publication;
mod team_ports;

// Available to direct module imports before either carrier is installed.
fn abort_diagnostics(m: &mut Module) {
    for (key, value) in [
        ("streamAbortName", "StreamAbortError"),
        ("streamAbortMessage", "model stream was aborted"),
        ("operationAborted", "operation aborted"),
    ] {
        m.line(&format!("export const {key} = {}", quote(value)));
    }
}

pub(super) const OUTPUTS: Registry = &[
    ("packages/core/src/internal/rust-host/abort-diagnostics.ts", abort_diagnostics),
    ("packages/core/src/internal/rust-host/run-receipts.ts", receipts::emit),
    ("packages/core/src/internal/rust-host/run-leases.ts", leases::emit),
    ("packages/core/src/internal/rust-host/run-team-ports.ts", team_ports::emit),
    ("packages/core/src/internal/rust-host/run-team-publication.ts", team_publication::emit),
    ("packages/core/src/internal/rust-host/run-team-scopes.ts", team_scopes::emit),
    ("packages/core/src/internal/rust-host/history-window.ts", history_window::emit),
    ("packages/core/src/internal/rust-host/run-team-wire.ts", team_wire::emit),
    ("packages/core/src/internal/rust-host/run-channels.ts", commands::channels),
    ("packages/core/src/internal/rust-host/run-capabilities.ts", capabilities::emit),
    ("packages/core/src/internal/rust-host/run-entry.ts", entry::emit),
    ("packages/core/src/internal/rust-host/run-child.ts", child::emit),
    ("packages/core/src/internal/rust-host/run-interceptors.ts", policy::emit),
    ("packages/core/src/internal/rust-host/run-model-stages.ts", model::emit),
    ("packages/core/src/internal/rust-host/run-team-commands.ts", team::emit),
    ("packages/core/src/internal/rust-host/run-request.ts", request::emit),
    (
        "packages/core/src/internal/rust-host/run-settlement.ts",
        settlement::emit,
    ),
    (
        "packages/core/src/internal/rust-host/run-engine-schema.ts",
        catalog::schemas,
    ),
    ("packages/core/src/internal/rust-host/run-hook-facts.ts", catalog::hooks),
    (
        "packages/core/src/internal/rust-host/run-session-response.ts",
        failures::emit,
    ),
    ("packages/core/src/internal/rust-host/run-commands.ts", commands::emit),
    ("packages/core/src/internal/rust-host/run-protocol.ts", emit_protocol),
    ("packages/core/src/internal/rust-host/run-ports.ts", ports::emit),
    ("packages/core/src/internal/rust-host/run-option-keys.ts", options::keys),
    (
        "packages/core/src/internal/rust-host/run-guard-limits.ts",
        options::guards,
    ),
    (
        "packages/core/src/internal/rust-host/run-registrations.ts",
        options::registrations,
    ),
    (
        "packages/core/src/internal/rust-host/run-admission-payload.ts",
        lifecycle::emit,
    ),
];

/// Fields are listed in observable property order. An input can contribute
/// more than one public field, or be spread intact (e.g. worker identity).
struct Field {
    source: &'static str,
    ty: &'static str,
    projection: Projection,
}
enum Projection {
    Copy,
    Spread,
    Select(&'static [(&'static str, &'static str)]),
}

fn field(source: &'static str, ty: &'static str) -> Field {
    Field {
        source,
        ty,
        projection: Projection::Copy,
    }
}

struct Variant {
    tags: Vec<&'static str>,
    fields: Vec<Field>,
}

impl Variant {
    fn shape(&self) -> String {
        let tags = self.tags.iter().map(|tag| quote(tag)).collect::<Vec<_>>().join(" | ");
        let mut fields = vec![format!("kind: {tags}")];
        fields.extend(self.fields.iter().map(|f| format!("{}: {}", f.source, f.ty)));
        format!("{{ {} }}", fields.join("; "))
    }

    fn project(&self, module: &mut Module, packet: &str) {
        for tag in &self.tags {
            module.line(&format!("    case {}:", quote(tag)));
        }
        let mut output = vec!["...identity".to_string()];
        for field in &self.fields {
            let name = field.source;
            let value = format!("{packet}.{name}");
            match field.projection {
                Projection::Copy => output.push(format!("{name}: {value}")),
                Projection::Spread => output.push(format!("...{value}")),
                Projection::Select(paths) => {
                    for (key, path) in paths {
                        output.push(format!("{key}: {value}{path}"));
                    }
                }
            }
        }
        module.line(&format!("      return {{ {} }}", output.join(", ")));
    }
}

type Fields = &'static [(&'static str, &'static str)];
enum Delivery {
    Immediate,
    Awaited,
    Decision,
}
struct Operation {
    name: &'static str,
    inputs: Fields,
    receipt: &'static str,
    delivery: Delivery,
}

fn packet(name: &str, fields: Fields) -> String {
    let mut columns = vec![format!("kind: {}", quote(name)), "id: number".to_string()];
    for (key, ty) in fields {
        assert!(!ty.contains(['\n', '\r', '`']), "invalid field type for {key}");
        columns.push(format!("{key}: {ty}"));
    }
    format!("{{ {} }}", columns.join("; "))
}

fn emit_protocol(m: &mut Module) {
    use protocol::{OPERATIONS, RECEIPTS};
    use std::collections::BTreeSet;
    protocol::imports(m);
    m.line("export type Effect =");
    m.line("  | ({ kind: 'memoryStore' } & MemoryStoreRequest)");
    let mut sync = vec![quote("memoryStore")];
    let mut names = BTreeSet::new();
    let mut replies = BTreeSet::from(["model", "modelClosed"]);
    for (name, _) in RECEIPTS {
        assert!(replies.insert(*name), "duplicate receipt {name}");
    }
    for op in OPERATIONS {
        assert!(names.insert(op.name), "duplicate effect {}", op.name);
        assert!(replies.contains(op.receipt), "missing reply for {}", op.name);
        if matches!(op.delivery, Delivery::Immediate) {
            sync.push(quote(op.name));
        }
        m.line(&format!("  | {}", packet(op.name, op.inputs)));
    }
    m.line(&format!(
        "export type Control = Extract<Effect, {{ kind: {} }}>",
        sync.join(" | ")
    ));
    m.line("export type Completion =");
    m.line("  | MemoryStoreCompletion | ModelCompletion | ModelClosed");
    for (name, fields) in RECEIPTS {
        m.line(&format!("  | {}", packet(name, fields)));
    }
    m.line("export type FailureDiagnostic = { type: string; message: string; code?: string }");
    m.line("export type ToolFault = { kind: 'fault'; error: number; diagnostic: FailureDiagnostic }");
    m.line("export type ToolReceipt = { kind: 'result'; result: ToolReply } | ToolFault");
    m.line("export type BodyReceipt = ToolReceipt | { kind: 'timedOut' }");
    m.line("export type StartedReceipt = BodyReceipt | { kind: 'pipelineTimedOut' }");
    m.line("export type ToolSettlement = { slot: number; outcome: StartedReceipt }");
}
