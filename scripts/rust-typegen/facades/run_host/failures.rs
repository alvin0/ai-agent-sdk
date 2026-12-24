//! The failure of a terminal publication. Rust builds the public error.
use super::{Module, quote};

const FAILURES: &[(&str, &str)] = &[
    ("memory", "; code: string; message: string"),
    ("runtime-aborted", ""),
    ("usage-required", ""),
    ("audit-unavailable", ""),
    ("history-limit", "; message: string"),
    ("event-buffer-overflow", ""),
    ("lifecycle-stopped", "; message: string"),
    ("ledger-limit", "; code: string; message: string"),
    ("program-tool-choice", "; message: string"),
    ("invalid-continuation", ""),
    ("host-failure", "; error: number"),
];

pub(super) fn emit(m: &mut Module) {
    m.line("export type RunFailure =");
    for (tag, payload) in FAILURES {
        m.line(&format!("  | {{ kind: {}{payload} }}", quote(tag)));
    }
}
